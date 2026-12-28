//! Zero-dependency TOML, YAML, and JSON/JSONC key-value line helpers shared by
//! `ctl-input` excerpt context detection and `ctl-core` diagnostic redaction.

/// Parsed leading key-value header on a single configuration line.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LeadingKey<'a> {
    /// Key text (unquoted when the source key was quoted).
    pub key: &'a str,
    /// Byte offset where the key begins on the line (after leading spaces or
    /// a YAML `- ` sequence indicator).
    pub key_start: usize,
    /// Byte offset of the `=` or `:` separator on the line.
    pub sep_pos: usize,
    /// Separator byte (`b'='` or `b':'`).
    pub sep: u8,
}

/// Count leading space and tab bytes at the start of `line`.
#[must_use]
pub fn line_indent(line: &str) -> usize {
    line.len() - line.trim_start_matches([' ', '\t']).len()
}

/// Return `true` when a trimmed line starts a `#`, `//`, or `/*` comment.
#[must_use]
pub fn is_comment_line(trimmed: &str) -> bool {
    trimmed.starts_with('#') || trimmed.starts_with("//") || trimmed.starts_with("/*")
}

/// Parse the leading key-value entry on `line`, stripping leading whitespace
/// and an optional YAML `- ` sequence prefix.
#[must_use]
pub fn parse_line_leading_key(line: &str) -> Option<LeadingKey<'_>> {
    let trimmed_start = line_indent(line);
    let rest = line.get(trimmed_start..)?;
    let key_start = rest.strip_prefix("- ").map_or(trimmed_start, |after_dash| {
        trimmed_start + 2 + line_indent(after_dash)
    });
    let key_slice = line.get(key_start..)?;
    let (key, sep_offset, sep) = parse_entry_key(key_slice)?;
    Some(LeadingKey {
        key,
        key_start,
        sep_pos: key_start + sep_offset,
        sep,
    })
}

/// Parse a quoted or bare key followed by `=` or `:` at the start of `slice`,
/// returning `(key, separator_byte_offset, separator_byte)`.
#[must_use]
pub fn parse_entry_key(slice: &str) -> Option<(&str, usize, u8)> {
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
        let sep_pos = end_quote + 1 + line_indent(after);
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

/// Strip a trailing `# ...` comment and surrounding horizontal whitespace from
/// a YAML value header.
#[must_use]
pub fn yaml_value_head(val: &str) -> &str {
    val.split('#')
        .next()
        .unwrap_or(val)
        .trim_end_matches([' ', '\t'])
}

/// Return `true` when `head` (already stripped of trailing comments) is a YAML
/// block scalar indicator such as `|`, `|-`, `|+`, `>`, `>-`, `>+`, or `|2-`.
#[must_use]
pub fn is_yaml_block_indicator(head: &str) -> bool {
    let Some(rest) = head.strip_prefix(['|', '>']) else {
        return false;
    };
    rest.len() <= 2
        && rest
            .bytes()
            .all(|byte| matches!(byte, b'-' | b'+' | b'1'..=b'9'))
}

/// If `val` begins an unclosed TOML multi-line string (`"""` or `'''`) that
/// does not close on the same line, return its opening quote byte.
#[must_use]
pub fn toml_triple_quote_open(val: &str) -> Option<u8> {
    let (delim, rest) = val
        .strip_prefix(r#"""""#)
        .map(|rest| (b'"', rest))
        .or_else(|| val.strip_prefix("'''").map(|rest| (b'\'', rest)))?;
    find_closing_triple_quote(rest, delim)
        .is_none()
        .then_some(delim)
}

/// Locate the byte offset immediately after the first unescaped closing `"""`
/// or `'''` delimiter inside `slice`.
#[must_use]
pub fn find_closing_triple_quote(slice: &str, delim: u8) -> Option<usize> {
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
