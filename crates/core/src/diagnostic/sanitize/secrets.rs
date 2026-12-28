//! Source-level secret value scanner for TOML, YAML, and JSON/JSONC excerpts.
//!
//! Covers single-line entries, unquoted and quoted YAML plain scalars
//! containing `,`/`{`/`}`, multi-line YAML block scalars (`|` / `>`) and
//! indented next-line values, TOML triple-quoted strings (`"""` / `'''`),
//! inline flow mappings, and exact structural leading context from
//! [`ctl_input::SourceExcerpt`](crate::input::SourceExcerpt).

use std::ops::Range;

use ctl_text::config_line::{
    LeadingKey, find_closing_triple_quote, is_comment_line, is_yaml_block_indicator, line_indent,
    parse_entry_key, parse_line_leading_key, toml_triple_quote_open, yaml_value_head,
};

use crate::diagnostic::format::SecretFieldMatcher;

/// Structural truncation state at the start of a scanned source excerpt.
#[cfg(any(
    test,
    feature = "input-yaml",
    feature = "input-json",
    feature = "input-jsonc",
    feature = "input-toml"
))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum LeadingTruncation {
    /// Excerpt starts at a clean mapping, array, or document boundary.
    None,
    /// Excerpt starts mid-line inside an oversized single line.
    MidLine,
    /// Excerpt starts inside a secret YAML block scalar owned at `key_indent`.
    YamlBlock { key_indent: usize },
    /// Excerpt starts inside an unclosed secret TOML triple-quoted string.
    TomlTripleQuote { delim: u8 },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum MultilineSecret {
    None,
    YamlBlock { key_indent: usize },
    TomlTripleQuote { delim: u8 },
}

/// Scan `source` for TOML, YAML, and JSON/JSONC secret values, returning byte
/// ranges of their values.
pub(crate) fn scan_secret_value_ranges(
    source: &str,
    secrets: &SecretFieldMatcher,
) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut state = MultilineSecret::None;
    let mut line_start = 0usize;

    for raw_line in source.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        state = scan_line_in_state(line, line_start, state, secrets, &mut ranges);
        line_start = line_start.saturating_add(raw_line.len()).saturating_add(1);
    }
    ranges
}

/// Like [`scan_secret_value_ranges`], additionally honoring exact leading
/// truncation or open multi-line context from a bounded excerpt.
#[cfg(any(
    test,
    feature = "input-yaml",
    feature = "input-json",
    feature = "input-jsonc",
    feature = "input-toml"
))]
pub(crate) fn scan_secret_value_ranges_with_truncation(
    source: &str,
    secrets: &SecretFieldMatcher,
    leading: LeadingTruncation,
) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut state = match leading {
        LeadingTruncation::None | LeadingTruncation::MidLine => MultilineSecret::None,
        LeadingTruncation::YamlBlock { key_indent } => MultilineSecret::YamlBlock { key_indent },
        LeadingTruncation::TomlTripleQuote { delim } => MultilineSecret::TomlTripleQuote { delim },
    };
    let mut line_start = 0usize;

    for (line_idx, raw_line) in source.split('\n').enumerate() {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if line_idx == 0 && leading == LeadingTruncation::MidLine {
            scan_truncated_first_line(line, line_start, secrets, &mut ranges);
        } else {
            state = scan_line_in_state(line, line_start, state, secrets, &mut ranges);
        }
        line_start = line_start.saturating_add(raw_line.len()).saturating_add(1);
    }
    ranges
}

fn scan_line_in_state(
    line: &str,
    line_start: usize,
    state: MultilineSecret,
    secrets: &SecretFieldMatcher,
    ranges: &mut Vec<Range<usize>>,
) -> MultilineSecret {
    match state {
        MultilineSecret::None => scan_normal_line(line, line_start, secrets, ranges),
        MultilineSecret::TomlTripleQuote { delim } => {
            scan_toml_multiline_line(line, line_start, delim, ranges)
        }
        MultilineSecret::YamlBlock { key_indent } => {
            scan_yaml_block_line(line, line_start, key_indent, secrets, ranges)
        }
    }
}

fn scan_toml_multiline_line(
    line: &str,
    line_start: usize,
    delim: u8,
    ranges: &mut Vec<Range<usize>>,
) -> MultilineSecret {
    let trimmed_start = line_indent(line);
    if let Some(close_end) = find_closing_triple_quote(line, delim) {
        if close_end > trimmed_start {
            ranges.push((line_start + trimmed_start)..(line_start + close_end));
        }
        MultilineSecret::None
    } else {
        push_trimmed_line_range(line, line_start, ranges);
        MultilineSecret::TomlTripleQuote { delim }
    }
}

fn scan_yaml_block_line(
    line: &str,
    line_start: usize,
    key_indent: usize,
    secrets: &SecretFieldMatcher,
    ranges: &mut Vec<Range<usize>>,
) -> MultilineSecret {
    let trimmed = line.trim_matches([' ', '\t']);
    if trimmed.is_empty() {
        return MultilineSecret::YamlBlock { key_indent };
    }
    let indent = line_indent(line);
    if indent > key_indent {
        ranges.push((line_start + indent)..(line_start + indent + trimmed.len()));
        MultilineSecret::YamlBlock { key_indent }
    } else {
        scan_normal_line(line, line_start, secrets, ranges)
    }
}

#[cfg(any(
    test,
    feature = "input-yaml",
    feature = "input-json",
    feature = "input-jsonc",
    feature = "input-toml"
))]
fn scan_truncated_first_line(
    line: &str,
    line_start: usize,
    secrets: &SecretFieldMatcher,
    ranges: &mut Vec<Range<usize>>,
) {
    if let Some(sep_idx) = find_truncated_entry_boundary(line) {
        if sep_idx > 0 {
            ranges.push(line_start..(line_start + sep_idx));
        }
        let rest_start = sep_idx.saturating_add(1);
        if rest_start < line.len() {
            scan_flow_entries(line, rest_start, line_start, secrets, ranges);
        }
    } else if !line.is_empty() {
        ranges.push(line_start..(line_start + line.len()));
    }
}

/// Locate the first `,` or `}` that terminates a mid-line truncated leading
/// entry without splitting inside a secret value that happens to contain `,`.
#[cfg(any(
    test,
    feature = "input-yaml",
    feature = "input-json",
    feature = "input-jsonc",
    feature = "input-toml"
))]
fn find_truncated_entry_boundary(line: &str) -> Option<usize> {
    for (idx, &byte) in line.as_bytes().iter().enumerate() {
        if !matches!(byte, b',' | b'}') {
            continue;
        }
        let before = line
            .get(..idx)
            .unwrap_or_default()
            .trim_end_matches([' ', '\t']);
        let closed_quote = before.ends_with('"') && !ends_with_escaped_quote(before);
        let after = line
            .get((idx + 1)..)
            .unwrap_or_default()
            .trim_start_matches([' ', '\t']);
        let next_is_entry = byte == b','
            && (after.is_empty() || (after.starts_with('"') && parse_entry_key(after).is_some()));
        if idx == 0 || closed_quote || next_is_entry {
            return Some(idx);
        }
    }
    None
}

#[cfg(any(
    test,
    feature = "input-yaml",
    feature = "input-json",
    feature = "input-jsonc",
    feature = "input-toml"
))]
fn ends_with_escaped_quote(text: &str) -> bool {
    let without_quote = text.strip_suffix('"').unwrap_or(text);
    let backslashes = without_quote
        .bytes()
        .rev()
        .take_while(|&byte| byte == b'\\')
        .count();
    backslashes % 2 == 1
}

fn scan_normal_line(
    line: &str,
    line_start: usize,
    secrets: &SecretFieldMatcher,
    ranges: &mut Vec<Range<usize>>,
) -> MultilineSecret {
    let trimmed = line.trim_start_matches([' ', '\t']);
    match (
        trimmed.is_empty() || is_comment_line(trimmed),
        trimmed.starts_with('{'),
    ) {
        (true, _) => MultilineSecret::None,
        (false, true) => {
            scan_flow_entries(line, 0, line_start, secrets, ranges);
            MultilineSecret::None
        }
        (false, false) => parse_line_leading_key(line).map_or(MultilineSecret::None, |leading| {
            scan_keyed_line(line, line_start, trimmed, leading, secrets, ranges)
        }),
    }
}

fn scan_keyed_line(
    line: &str,
    line_start: usize,
    trimmed: &str,
    leading: LeadingKey<'_>,
    secrets: &SecretFieldMatcher,
    ranges: &mut Vec<Range<usize>>,
) -> MultilineSecret {
    let LeadingKey {
        key,
        key_start,
        sep_pos,
        sep,
    } = leading;
    let raw_val_start = sep_pos + 1;
    let val_slice = line.get(raw_val_start..).unwrap_or_default();
    let leading_ws = line_indent(val_slice);
    let val_trimmed = val_slice.trim_matches([' ', '\t']);
    let val_start = raw_val_start + leading_ws;
    let val_end = val_start + val_trimmed.len();

    let yaml_head = yaml_value_head(val_trimmed);
    let is_json_flow = trimmed.starts_with('"')
        && sep == b':'
        && !val_trimmed.is_empty()
        && !is_yaml_block_indicator(yaml_head)
        && is_json_flow_rhs(val_trimmed);
    match (is_json_flow, secrets.is_secret(key)) {
        (true, _) => {
            scan_flow_entries(line, 0, line_start, secrets, ranges);
            MultilineSecret::None
        }
        (false, false) => {
            if val_trimmed.starts_with('{') {
                scan_flow_entries(line, val_start, line_start, secrets, ranges);
            }
            MultilineSecret::None
        }
        (false, true) => {
            if val_end > val_start {
                ranges.push((line_start + val_start)..(line_start + val_end));
            }
            match (
                toml_triple_quote_open(val_trimmed),
                sep == b':' && (yaml_head.is_empty() || is_yaml_block_indicator(yaml_head)),
            ) {
                (Some(delim), _) => MultilineSecret::TomlTripleQuote { delim },
                (None, true) => MultilineSecret::YamlBlock {
                    key_indent: key_start,
                },
                (None, false) => MultilineSecret::None,
            }
        }
    }
}

fn scan_flow_entries(
    line: &str,
    from: usize,
    line_start: usize,
    secrets: &SecretFieldMatcher,
    ranges: &mut Vec<Range<usize>>,
) {
    for (entry_start, entry_end) in split_flow_entries(line, from) {
        if let Some(rel_range) = secret_entry_value_range(line, entry_start..entry_end, secrets) {
            ranges.push((line_start + rel_range.start)..(line_start + rel_range.end));
        }
    }
}

fn split_flow_entries(line: &str, from: usize) -> Vec<(usize, usize)> {
    let bytes = line.as_bytes();
    let mut entries = Vec::new();
    let mut start = from;
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    let mut bracket_depth = 0usize;

    for (idx, &byte) in bytes.iter().enumerate().skip(from) {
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
    let trimmed_start = entry.start + line_indent(slice);
    let rest = line.get(trimmed_start..entry.end)?;
    let key_start = rest.strip_prefix("- ").map_or(trimmed_start, |after_dash| {
        trimmed_start + 2 + line_indent(after_dash)
    });
    let key_slice = line.get(key_start..entry.end)?;
    let (key, sep_offset, _sep) = parse_entry_key(key_slice)?;
    if !secrets.is_secret(key) {
        return None;
    }

    let raw_val_start = key_start + sep_offset + 1;
    let val_slice = line.get(raw_val_start..entry.end)?;
    let leading_ws = line_indent(val_slice);
    let trimmed_val = val_slice.trim_matches([' ', '\t']);
    let val_start = raw_val_start + leading_ws;
    let val_end = val_start + trimmed_val.len();
    (val_end > val_start).then_some(val_start..val_end)
}

fn is_json_flow_rhs(val: &str) -> bool {
    val.starts_with(['"', '{', '['])
        || val.split_once([',', '}', ']']).is_some_and(|(head, tail)| {
            let head = head.trim_matches([' ', '\t']);
            let after_close = tail.trim_start_matches([' ', '\t', '}', ']', ',']);
            let after_open = after_close.trim_start_matches([' ', '\t', '{', '[']);
            let valid_primitive = matches!(head, "true" | "false" | "null") || is_json_number(head);
            let json_tail = after_close.is_empty()
                || (after_open.starts_with('"') && parse_entry_key(after_open).is_some());
            valid_primitive && json_tail
        })
}

fn is_json_number(text: &str) -> bool {
    let unsigned = text.strip_prefix('-').unwrap_or(text);
    unsigned.as_bytes().first().is_some_and(u8::is_ascii_digit)
        && unsigned
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'.' | b'e' | b'E' | b'+' | b'-'))
}

fn push_trimmed_line_range(line: &str, line_start: usize, ranges: &mut Vec<Range<usize>>) {
    let indent = line_indent(line);
    let trimmed = line.trim_matches([' ', '\t']);
    if !trimmed.is_empty() {
        ranges.push((line_start + indent)..(line_start + indent + trimmed.len()));
    }
}
