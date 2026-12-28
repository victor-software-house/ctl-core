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

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum YamlBlockMode {
    #[default]
    Block,
    Indented,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct ScanState {
    context: LeadingContext,
    yaml: YamlBlockMode,
}

impl ScanState {
    fn from_context(context: LeadingContext) -> Self {
        Self {
            context,
            yaml: YamlBlockMode::Block,
        }
    }

    fn yaml(key: &str, key_indent: usize, yaml: YamlBlockMode) -> Self {
        Self {
            context: LeadingContext::YamlBlock {
                key: key.to_owned(),
                key_indent,
            },
            yaml,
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
                .fold(ScanState::default(), |state, raw| {
                    advance_line(state, raw.strip_suffix('\r').unwrap_or(raw))
                })
                .context
        }
        (false, _) => LeadingContext::MidLine,
    }
}

fn advance_line(state: ScanState, line: &str) -> ScanState {
    let blank = line.trim_matches([' ', '\t']).is_empty();
    match (&state.context, state.yaml) {
        (LeadingContext::TomlTripleQuote { key: _, delim }, _)
            if find_closing_triple_quote(line, *delim).is_some() =>
        {
            ScanState::default()
        }
        (LeadingContext::TomlTripleQuote { key: _, delim: _ }, _) => state,
        (LeadingContext::YamlBlock { key: _, key_indent }, YamlBlockMode::Block)
            if blank || line_indent(line) > *key_indent =>
        {
            state
        }
        (
            LeadingContext::YamlBlock {
                key: _,
                key_indent: _,
            },
            YamlBlockMode::Indented,
        ) if blank => state,
        (LeadingContext::YamlBlock { key: _, key_indent }, YamlBlockMode::Indented)
            if line_indent(line) > *key_indent =>
        {
            match parse_line_leading_key(line) {
                Some(LeadingKey {
                    key: _,
                    key_start: _,
                    sep_pos: _,
                    sep: b':',
                }) => open_multiline_on_line(line),
                Some(_) | None => state,
            }
        }
        (
            LeadingContext::Clean
            | LeadingContext::MidLine
            | LeadingContext::YamlBlock {
                key: _,
                key_indent: _,
            },
            _,
        ) => open_multiline_on_line(line),
    }
}

fn open_multiline_on_line(line: &str) -> ScanState {
    let trimmed = line.trim_start_matches([' ', '\t']);
    if trimmed.is_empty() || is_comment_line(trimmed) {
        return ScanState::default();
    }
    parse_line_leading_key(line).map_or_else(ScanState::default, |leading| {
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
            sep == b':' && is_yaml_block_indicator(yaml_head),
            sep == b':' && yaml_head.is_empty(),
        ) {
            (Some(delim), _, _) => ScanState::from_context(LeadingContext::TomlTripleQuote {
                key: key.to_owned(),
                delim,
            }),
            (None, true, _) => ScanState::yaml(key, key_start, YamlBlockMode::Block),
            (None, false, true) => ScanState::yaml(key, key_start, YamlBlockMode::Indented),
            (None, false, false) => ScanState::default(),
        }
    })
}
