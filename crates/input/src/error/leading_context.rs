//! Structural context detection at the start offset of a [`SourceExcerpt`].
//!
//! Scans the prefix of an input text up to an excerpt's start byte so
//! diagnostic redactors know whether a truncated excerpt begins mid-line or
//! inside an open YAML block scalar or TOML multi-line string without guessing
//! from the truncated slice or retaining any secret value bytes.

use ctl_text::config_line::{
    LeadingKey, find_closing_triple_quote, is_comment_line, is_yaml_block_indicator, line_indent,
    parse_line_leading_key, toml_triple_quote_open, yaml_value_head,
};

#[cfg(doc)]
use super::input_error::SourceExcerpt;

/// Enclosing structural context at the first byte of a [`SourceExcerpt`].
#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum LeadingContext {
    /// Excerpt begins at a normal document, mapping, or array boundary.
    #[default]
    Clean,
    /// Excerpt begins partway through an oversized single line.
    MidLine,
    /// Excerpt begins inside a YAML block scalar (`|` / `>`) or indented
    /// value belonging to `key` at column `key_indent`.
    YamlBlock {
        /// Key name owning the enclosing block scalar.
        key: String,
        /// Column offset of `key` on its opening line.
        key_indent: usize,
    },
    /// Excerpt begins inside an unclosed TOML multi-line string (`"""` or
    /// `'''`) belonging to `key`.
    TomlTripleQuote {
        /// Key name owning the enclosing multi-line string.
        key: String,
        /// Opening quote byte (`b'"'` or `b'\''`).
        delim: u8,
    },
}

impl LeadingContext {
    fn yaml_block(key: &str, key_indent: usize) -> Self {
        Self::YamlBlock {
            key: key.to_owned(),
            key_indent,
        }
    }
}

/// Inspect `source[..start]` to determine what construct (if any) is open at
/// byte offset `start`.
pub(crate) fn detect(source: &str, start: usize) -> LeadingContext {
    match (start == 0, source.as_bytes().get(start.wrapping_sub(1))) {
        (true, _) => LeadingContext::Clean,
        (false, Some(&b'\n')) => {
            let prefix = source.get(..(start - 1)).unwrap_or_default();
            prefix
                .split('\n')
                .fold(LeadingContext::Clean, |state, raw| {
                    advance_line(state, raw.strip_suffix('\r').unwrap_or(raw))
                })
        }
        (false, _) => LeadingContext::MidLine,
    }
}

fn advance_line(state: LeadingContext, line: &str) -> LeadingContext {
    match state {
        LeadingContext::TomlTripleQuote { key: _, delim }
            if find_closing_triple_quote(line, delim).is_some() =>
        {
            LeadingContext::Clean
        }
        other @ LeadingContext::TomlTripleQuote { key: _, delim: _ } => other,
        other @ LeadingContext::YamlBlock { key: _, key_indent }
            if line.trim_matches([' ', '\t']).is_empty() || line_indent(line) > key_indent =>
        {
            other
        }
        LeadingContext::Clean
        | LeadingContext::MidLine
        | LeadingContext::YamlBlock {
            key: _,
            key_indent: _,
        } => open_multiline_on_line(line),
    }
}

fn open_multiline_on_line(line: &str) -> LeadingContext {
    let trimmed = line.trim_start_matches([' ', '\t']);
    if trimmed.is_empty() || is_comment_line(trimmed) {
        return LeadingContext::Clean;
    }
    parse_line_leading_key(line).map_or(LeadingContext::Clean, |leading| {
        let LeadingKey {
            key,
            key_start,
            sep_pos,
            sep,
        } = leading;
        let val_trimmed = line
            .get((sep_pos + 1)..)
            .unwrap_or_default()
            .trim_matches([' ', '\t']);
        let yaml_head = yaml_value_head(val_trimmed);
        match (
            toml_triple_quote_open(val_trimmed),
            sep == b':' && (yaml_head.is_empty() || is_yaml_block_indicator(yaml_head)),
        ) {
            (Some(delim), _) => LeadingContext::TomlTripleQuote {
                key: key.to_owned(),
                delim,
            },
            (None, true) => LeadingContext::yaml_block(key, key_start),
            (None, false) => LeadingContext::Clean,
        }
    })
}
