//! Rust string-literal decoding and compile-time common-indent stripping.
//!
//! `dedent_source` mirrors `ctl_core::document::CodeBlock::dedent` exactly so
//! static literals folded at compile time produce byte-identical text to
//! dynamic expressions dedented at run time.

use proc_macro2::Literal;

/// Strip one blank leading/trailing line and shared leading space/tab
/// indentation across non-empty lines while keeping relative indentation.
#[must_use]
pub(crate) fn dedent_source(raw: &str) -> String {
    let normalized = raw.replace("\r\n", "\n");
    let mut lines: Vec<&str> = normalized.split('\n').collect();
    if lines
        .first()
        .is_some_and(|line| line.bytes().all(|b| matches!(b, b' ' | b'\t')))
    {
        lines.remove(0);
    }
    if lines
        .last()
        .is_some_and(|line| line.bytes().all(|b| matches!(b, b' ' | b'\t')))
    {
        let _ = lines.pop();
    }
    let min_indent = lines
        .iter()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            line.bytes()
                .take_while(|b| matches!(b, b' ' | b'\t'))
                .count()
        })
        .min()
        .unwrap_or(0);
    let mut out = String::with_capacity(normalized.len());
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            out.push('\n');
        }
        if line.trim().is_empty() {
            continue;
        }
        let trim_at = min_indent.min(line.len());
        out.push_str(&line[trim_at..]);
    }
    out
}

/// Decode a Rust string literal (`"..."`, `r"..."`, `r#"..."#`) into its
/// runtime `String` value, returning `None` for non-string literals.
#[must_use]
pub(crate) fn decode_string_literal(lit: &Literal) -> Option<String> {
    let repr = lit.to_string();
    if let Some(rest) = repr.strip_prefix('r') {
        let hashes = rest.bytes().take_while(|b| *b == b'#').count();
        let after_hashes = &rest[hashes..];
        let body = after_hashes.strip_prefix('"')?;
        let closing_len = 1 + hashes;
        if body.len() < closing_len {
            return None;
        }
        let (content, suffix) = body.split_at(body.len() - closing_len);
        if !suffix.starts_with('"') || !suffix[1..].bytes().all(|b| b == b'#') {
            return None;
        }
        return Some(content.replace("\r\n", "\n"));
    }
    let inner = repr.strip_prefix('"')?.strip_suffix('"')?;
    unescape_quoted(inner)
}

fn unescape_quoted(inner: &str) -> Option<String> {
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\r' && chars.peek() == Some(&'\n') {
            continue;
        }
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        let escaped = chars.next()?;
        match escaped {
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            '\\' => out.push('\\'),
            '0' => out.push('\0'),
            '\'' => out.push('\''),
            '"' => out.push('"'),
            '\n' | '\r' => {
                if escaped == '\r' && chars.peek() == Some(&'\n') {
                    let _ = chars.next();
                }
                while let Some(&next) = chars.peek() {
                    if matches!(next, ' ' | '\t' | '\n' | '\r') {
                        let _ = chars.next();
                    } else {
                        break;
                    }
                }
            }
            'x' => {
                let hi = chars.next()?;
                let lo = chars.next()?;
                let hex = format!("{hi}{lo}");
                let byte = u8::from_str_radix(&hex, 16).ok()?;
                if byte > 0x7f {
                    return None;
                }
                out.push(char::from(byte));
            }
            'u' => {
                if chars.next() != Some('{') {
                    return None;
                }
                let mut hex = String::new();
                for digit in chars.by_ref() {
                    if digit == '}' {
                        break;
                    }
                    if digit != '_' {
                        hex.push(digit);
                    }
                }
                let scalar = u32::from_str_radix(&hex, 16).ok()?;
                out.push(char::from_u32(scalar)?);
            }
            _ => return None,
        }
    }
    Some(out)
}
