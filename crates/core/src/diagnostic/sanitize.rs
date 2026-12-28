//! Zero-panic source-excerpt sanitization and secret span redaction with exact
//! byte-offset remapping.

use std::ops::Range;

use ctl_text::unsafe_chars::is_unsafe;

use super::format::SecretFieldMatcher;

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

/// Scan `source` for TOML (`key = val`), YAML (`key: val`), and JSON/JSONC
/// (`"key": val`, including inline `{ ... }` objects and unterminated strings)
/// entries whose key matches `secrets`, returning byte ranges of their values.
pub(crate) fn scan_secret_value_ranges(
    source: &str,
    secrets: &SecretFieldMatcher,
) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut line_start = 0usize;

    for raw_line in source.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let trimmed = line.trim_start();
        let is_comment =
            trimmed.starts_with('#') || trimmed.starts_with("//") || trimmed.starts_with("/*");
        if !is_comment {
            for (entry_start, entry_end) in split_entries_on_line(line) {
                if let Some(rel_range) =
                    secret_entry_value_range(line, entry_start..entry_end, secrets)
                {
                    ranges.push((line_start + rel_range.start)..(line_start + rel_range.end));
                }
            }
        }
        line_start = line_start.saturating_add(raw_line.len()).saturating_add(1);
    }
    ranges
}

fn split_entries_on_line(line: &str) -> Vec<(usize, usize)> {
    let bytes = line.as_bytes();
    let mut entries = Vec::new();
    let mut start = 0usize;
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    let mut bracket_depth = 0usize;

    for (idx, &byte) in bytes.iter().enumerate() {
        match quote {
            Some(delim) => match (escaped, byte) {
                (true, _) => escaped = false,
                (false, b'\\') if delim == b'"' => escaped = true,
                (false, current) if current == delim => quote = None,
                (false, _) => {}
            },
            None => match byte {
                b'"' | b'\'' => quote = Some(byte),
                b'[' => bracket_depth += 1,
                b']' => bracket_depth = bracket_depth.saturating_sub(1),
                b'{' | b'}' | b',' if bracket_depth == 0 => {
                    if idx > start {
                        entries.push((start, idx));
                    }
                    start = idx + 1;
                }
                _ => {}
            },
        }
    }
    if start < bytes.len() {
        entries.push((start, bytes.len()));
    }
    entries
}

fn secret_entry_value_range(
    line: &str,
    entry: Range<usize>,
    secrets: &SecretFieldMatcher,
) -> Option<Range<usize>> {
    let slice = line.get(entry.clone())?;
    let trimmed_start = entry.start + (slice.len() - slice.trim_start_matches([' ', '\t']).len());
    let rest = line.get(trimmed_start..entry.end)?;
    let key_start = rest.strip_prefix("- ").map_or(trimmed_start, |after_dash| {
        trimmed_start + 2 + (after_dash.len() - after_dash.trim_start_matches([' ', '\t']).len())
    });
    let key_slice = line.get(key_start..entry.end)?;
    let (key, sep_offset) = parse_entry_key(key_slice)?;
    if !secrets.is_secret(key) {
        return None;
    }

    let raw_val_start = key_start + sep_offset + 1;
    let val_slice = line.get(raw_val_start..entry.end)?;
    let leading_ws = val_slice.len() - val_slice.trim_start_matches([' ', '\t']).len();
    let trimmed_val = val_slice.trim_matches([' ', '\t']);
    let val_start = raw_val_start + leading_ws;
    let val_end = val_start + trimmed_val.len();
    (val_end > val_start).then_some(val_start..val_end)
}

fn parse_entry_key(slice: &str) -> Option<(&str, usize)> {
    let first = slice.as_bytes().first().copied()?;
    if first == b'"' || first == b'\'' {
        let mut escaped = false;
        let mut close_idx = None;
        for (idx, &byte) in slice.as_bytes().iter().enumerate().skip(1) {
            match (escaped, byte) {
                (true, _) => escaped = false,
                (false, b'\\') if first == b'"' => escaped = true,
                (false, current) if current == first => {
                    close_idx = Some(idx);
                    break;
                }
                (false, _) => {}
            }
        }
        let end_quote = close_idx?;
        let key = slice.get(1..end_quote)?;
        let after = slice.get((end_quote + 1)..)?;
        let ws = after.len() - after.trim_start_matches([' ', '\t']).len();
        let sep_pos = end_quote + 1 + ws;
        let sep = slice.as_bytes().get(sep_pos).copied()?;
        matches!(sep, b'=' | b':').then_some((key, sep_pos))
    } else {
        let sep_pos = slice.find(['=', ':'])?;
        let raw_key = slice.get(..sep_pos)?.trim_end_matches([' ', '\t']);
        let valid = !raw_key.is_empty()
            && !raw_key.contains(char::is_whitespace)
            && !raw_key.contains("//");
        valid.then_some((raw_key, sep_pos))
    }
}
