//! Source-level secret value scanner for TOML, YAML, and JSON/JSONC excerpts.
//!
//! Covers single-line entries, unquoted plain scalars containing `,`/`{`/`}`,
//! multi-line YAML block scalars (`|` / `>`) and indented next-line values,
//! TOML triple-quoted strings (`"""` / `'''`), inline flow mappings, and
//! truncated leading excerpts.

use std::ops::Range;

use crate::diagnostic::format::SecretFieldMatcher;

/// How the beginning of a scanned source excerpt was truncated relative to the
/// original input document.
#[cfg(any(
    test,
    feature = "input-yaml",
    feature = "input-json",
    feature = "input-jsonc",
    feature = "input-toml"
))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum LeadingTruncation {
    /// Excerpt starts at byte 0 of the input.
    None,
    /// Excerpt starts mid-line inside an oversized single line.
    MidLine,
    /// Excerpt starts on a later line boundary (`byte_offset > 0`).
    MidDocument,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum MultilineSecret {
    None,
    #[cfg(any(
        test,
        feature = "input-yaml",
        feature = "input-json",
        feature = "input-jsonc",
        feature = "input-toml"
    ))]
    LeadingOrphan,
    YamlBlock {
        key_indent: usize,
    },
    TomlTripleQuote {
        delim: u8,
    },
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

/// Like [`scan_secret_value_ranges`], additionally redacting truncated leading
/// fragments when the excerpt began mid-line or mid-document.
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
        LeadingTruncation::MidDocument => MultilineSecret::LeadingOrphan,
        LeadingTruncation::None | LeadingTruncation::MidLine => MultilineSecret::None,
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
        #[cfg(any(
            test,
            feature = "input-yaml",
            feature = "input-json",
            feature = "input-jsonc",
            feature = "input-toml"
        ))]
        MultilineSecret::LeadingOrphan => {
            scan_leading_orphan_line(line, line_start, secrets, ranges)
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
fn scan_leading_orphan_line(
    line: &str,
    line_start: usize,
    secrets: &SecretFieldMatcher,
    ranges: &mut Vec<Range<usize>>,
) -> MultilineSecret {
    let trimmed = line.trim_matches([' ', '\t']);
    match (
        trimmed.is_empty() || is_comment_line(trimmed),
        line_starts_structure_or_key(trimmed),
    ) {
        (true, _) => MultilineSecret::LeadingOrphan,
        (false, true) => scan_normal_line(line, line_start, secrets, ranges),
        (false, false) => {
            push_trimmed_line_range(line, line_start, ranges);
            if trimmed.contains(r#"""""#) || trimmed.contains("'''") {
                MultilineSecret::None
            } else {
                MultilineSecret::LeadingOrphan
            }
        }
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
            && (after.is_empty()
                || (after.starts_with('"') && parse_entry_key_with_sep(after).is_some()));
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

#[derive(Clone, Copy)]
struct LeadingKey<'a> {
    key: &'a str,
    key_start: usize,
    sep_pos: usize,
    sep: u8,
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

    let is_json_flow = trimmed.starts_with('"')
        && sep == b':'
        && !val_trimmed.is_empty()
        && !is_yaml_block_indicator(val_trimmed);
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
                sep == b':' && (val_trimmed.is_empty() || is_yaml_block_indicator(val_trimmed)),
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
    let (key, sep_offset, _sep) = parse_entry_key_with_sep(key_slice)?;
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

fn parse_line_leading_key(line: &str) -> Option<LeadingKey<'_>> {
    let trimmed_start = line_indent(line);
    let rest = line.get(trimmed_start..)?;
    let key_start = rest.strip_prefix("- ").map_or(trimmed_start, |after_dash| {
        trimmed_start + 2 + line_indent(after_dash)
    });
    let key_slice = line.get(key_start..)?;
    let (key, sep_offset, sep) = parse_entry_key_with_sep(key_slice)?;
    Some(LeadingKey {
        key,
        key_start,
        sep_pos: key_start + sep_offset,
        sep,
    })
}

fn parse_entry_key_with_sep(slice: &str) -> Option<(&str, usize, u8)> {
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
        let ws = line_indent(after);
        let sep_pos = end_quote + 1 + ws;
        let sep = slice.as_bytes().get(sep_pos).copied()?;
        matches!(sep, b'=' | b':').then_some((key, sep_pos, sep))
    } else {
        let sep_pos = slice.find(['=', ':'])?;
        let sep = slice.as_bytes().get(sep_pos).copied()?;
        let raw_key = slice.get(..sep_pos)?.trim_end_matches([' ', '\t']);
        let valid = !raw_key.is_empty()
            && !raw_key.contains(char::is_whitespace)
            && !raw_key.contains("//");
        valid.then_some((raw_key, sep_pos, sep))
    }
}

fn is_comment_line(trimmed: &str) -> bool {
    trimmed.starts_with('#') || trimmed.starts_with("//") || trimmed.starts_with("/*")
}

fn line_indent(line: &str) -> usize {
    line.len() - line.trim_start_matches([' ', '\t']).len()
}

fn push_trimmed_line_range(line: &str, line_start: usize, ranges: &mut Vec<Range<usize>>) {
    let indent = line_indent(line);
    let trimmed = line.trim_matches([' ', '\t']);
    if !trimmed.is_empty() {
        ranges.push((line_start + indent)..(line_start + indent + trimmed.len()));
    }
}

#[cfg(any(
    test,
    feature = "input-yaml",
    feature = "input-json",
    feature = "input-jsonc",
    feature = "input-toml"
))]
fn line_starts_structure_or_key(trimmed: &str) -> bool {
    if trimmed.starts_with(['[', '{', '}', ']']) || matches!(trimmed, "---" | "...") {
        return true;
    }
    let candidate = trimmed
        .strip_prefix("- ")
        .map_or(trimmed, |rest| rest.trim_start_matches([' ', '\t']));
    parse_entry_key_with_sep(candidate).is_some()
}

fn is_yaml_block_indicator(val: &str) -> bool {
    let head = val
        .split('#')
        .next()
        .unwrap_or(val)
        .trim_end_matches([' ', '\t']);
    let Some(rest) = head.strip_prefix(['|', '>']) else {
        return false;
    };
    rest.len() <= 2
        && rest
            .bytes()
            .all(|byte| matches!(byte, b'-' | b'+' | b'1'..=b'9'))
}

fn toml_triple_quote_open(val: &str) -> Option<u8> {
    let (delim, rest) = val
        .strip_prefix(r#"""""#)
        .map(|rest| (b'"', rest))
        .or_else(|| val.strip_prefix("'''").map(|rest| (b'\'', rest)))?;
    find_closing_triple_quote(rest, delim)
        .is_none()
        .then_some(delim)
}

fn find_closing_triple_quote(slice: &str, delim: u8) -> Option<usize> {
    let bytes = slice.as_bytes();
    let mut idx = 0usize;
    let mut escaped = false;
    while idx < bytes.len() {
        let byte = bytes.get(idx).copied()?;
        if escaped {
            escaped = false;
            idx += 1;
            continue;
        }
        if delim == b'"' && byte == b'\\' {
            escaped = true;
            idx += 1;
            continue;
        }
        if byte == delim
            && bytes.get(idx + 1).copied() == Some(delim)
            && bytes.get(idx + 2).copied() == Some(delim)
        {
            return Some(idx + 3);
        }
        idx += 1;
    }
    None
}
