//! Zero-panic source-excerpt sanitization and secret span redaction with exact
//! byte-offset remapping.

mod secrets;

use std::ops::Range;

use ctl_text::unsafe_chars::is_unsafe;
pub(crate) use secrets::scan_secret_value_ranges;
#[cfg(any(
    test,
    feature = "input-yaml",
    feature = "input-json",
    feature = "input-jsonc",
    feature = "input-toml"
))]
pub(crate) use secrets::{LeadingTruncation, scan_secret_value_ranges_with_truncation};

use crate::document::{Role, Span, Text};

/// Visible mask replacing secret-tagged source spans prior to rendering.
pub(crate) const REDACTED_MASK: &str = "<redacted>";

/// Result of redacting secret spans and neutralizing control/bidi characters
/// in one source excerpt while tracking remapped byte offsets.
pub(crate) struct SanitizedSource {
    pub(crate) text: String,
    offset_map: Vec<usize>,
}

impl SanitizedSource {
    /// Redact `redacted_spans` (replacing each with `<redacted>`) and replace
    /// every unsafe control or bidi character (except `\n` and `\t`) with a
    /// visible escape placeholder while preserving an exact offset map.
    pub(crate) fn from_raw(source: &str, redacted_spans: &[Range<usize>]) -> Self {
        let (masked, mask_map) = apply_redactions(source, redacted_spans);
        let (clean, clean_map) = escape_unsafe_with_map(&masked);
        let offset_map = mask_map
            .into_iter()
            .map(|mid| clean_map.get(mid).copied().unwrap_or(clean.len()))
            .collect();
        Self {
            text: clean,
            offset_map,
        }
    }

    /// Map an original byte `range` inside the raw source onto valid UTF-8
    /// char boundaries in [`Self::text`].
    pub(crate) fn remap_span(&self, range: Range<usize>) -> Range<usize> {
        let len = self.text.len();
        let last_raw = self.offset_map.len().saturating_sub(1);
        let raw_start = range.start.min(last_raw);
        let raw_end = range.end.min(last_raw).max(raw_start);
        let mapped_start = self
            .offset_map
            .get(raw_start)
            .copied()
            .unwrap_or(len)
            .min(len);
        let mapped_end = self
            .offset_map
            .get(raw_end)
            .copied()
            .unwrap_or(len)
            .min(len);
        let start = self.text.floor_char_boundary(mapped_start);
        let end = self.text.ceil_char_boundary(mapped_end.max(start));
        start..end
    }
}

/// Replace control characters (C0/C1, DEL, ESC/OSC) and Unicode bidi/line
/// separators with visible Rust-style escape placeholders, keeping `\n` and
/// `\t` intact so multi-line snippets preserve layout.
#[must_use]
pub fn sanitize_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        push_sanitized_char(&mut out, ch);
    }
    out
}

/// Sanitize every span's text inside `text` while preserving semantic
/// [`Role`]s, hard line breaks, and [`Link`](crate::document::Link)s.
#[must_use]
pub fn sanitize_rich_text(text: &Text) -> Text {
    text.spans()
        .iter()
        .map(|span| {
            if span.role() == Role::LineBreak {
                return Span::hard_break();
            }
            let clean = sanitize_text(span.text());
            match span.link() {
                Some(link) => Span::linked(span.role(), clean, link.clone()),
                None => Span::new(span.role(), clean),
            }
        })
        .collect()
}

fn push_sanitized_char(out: &mut String, ch: char) {
    match ch {
        '\n' | '\t' => out.push(ch),
        c if is_unsafe(c) => {
            for escaped in c.escape_unicode() {
                out.push(escaped);
            }
        }
        other => out.push(other),
    }
}

fn apply_redactions(source: &str, raw_spans: &[Range<usize>]) -> (String, Vec<usize>) {
    let mut ranges: Vec<Range<usize>> = raw_spans
        .iter()
        .filter_map(|span| {
            let start = source.floor_char_boundary(span.start.min(source.len()));
            let end = source.ceil_char_boundary(span.end.min(source.len()));
            (end > start).then_some(start..end)
        })
        .collect();
    if ranges.is_empty() {
        let identity = (0..=source.len()).collect();
        return (source.to_owned(), identity);
    }
    ranges.sort_by_key(|range| (range.start, range.end));
    let merged = merge_overlapping(ranges);

    let mut out = String::with_capacity(source.len());
    let mut map = vec![0usize; source.len() + 1];
    let mut cursor = 0usize;

    for range in merged {
        if cursor < range.start {
            let prefix = source.get(cursor..range.start).unwrap_or_default();
            for offset in cursor..range.start {
                if let Some(slot) = map.get_mut(offset) {
                    *slot = out.len() + (offset - cursor);
                }
            }
            out.push_str(prefix);
        }
        let redaction_start = out.len();
        out.push_str(REDACTED_MASK);
        let redaction_end = out.len();
        if let Some(slot) = map.get_mut(range.start) {
            *slot = redaction_start;
        }
        for offset in (range.start + 1)..range.end {
            if let Some(slot) = map.get_mut(offset) {
                *slot = redaction_end;
            }
        }
        cursor = range.end;
    }

    if cursor < source.len() {
        let tail = source.get(cursor..).unwrap_or_default();
        for offset in cursor..source.len() {
            if let Some(slot) = map.get_mut(offset) {
                *slot = out.len() + (offset - cursor);
            }
        }
        out.push_str(tail);
    }
    if let Some(last) = map.last_mut() {
        *last = out.len();
    }
    (out, map)
}

fn merge_overlapping(sorted: Vec<Range<usize>>) -> Vec<Range<usize>> {
    let mut merged: Vec<Range<usize>> = Vec::with_capacity(sorted.len());
    for range in sorted {
        match merged.last_mut() {
            Some(prev) if range.start <= prev.end => {
                prev.end = prev.end.max(range.end);
            }
            _ => merged.push(range),
        }
    }
    merged
}

fn escape_unsafe_with_map(source: &str) -> (String, Vec<usize>) {
    let mut out = String::with_capacity(source.len());
    let mut map = vec![0usize; source.len() + 1];
    for (idx, ch) in source.char_indices() {
        let out_start = out.len();
        push_sanitized_char(&mut out, ch);
        let char_len = ch.len_utf8();
        for byte_pos in idx..(idx + char_len) {
            if let Some(slot) = map.get_mut(byte_pos) {
                *slot = out_start;
            }
        }
    }
    if let Some(last) = map.last_mut() {
        *last = out.len();
    }
    (out, map)
}
