//! Core structured diagnostic types built with `bok` derive macros and
//! semantic [`Text`] spans.

use std::{error::Error, fmt, num::NonZeroU8, ops::Range};

use bok::{Builder, EnumStr, Getter, With};

use super::{markdown::diagnostic_to_document, sanitize::sanitize_text};
use crate::{
    document::{Document, MarkdownOptions, Text},
    model::{ErrorBody, InputProblem},
};

/// Diagnostic severity controlling header prefix and theme role.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, EnumStr)]
#[bok(rename_all = "snake_case")]
#[cfg_attr(feature = "json", bok(serde))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "schema", serde(rename_all = "snake_case"))]
pub enum Severity {
    /// Command failure that prevents completion.
    #[default]
    Error,
    /// Non-fatal problem that merits attention.
    Warning,
    /// Supplementary factual note.
    Note,
    /// Concrete recovery guidance.
    Help,
}

/// Visual role of an annotated source span inside a [`Diagnostic`].
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, EnumStr)]
#[bok(rename_all = "snake_case")]
pub enum SpanRole {
    /// Primary offending source span (highlighted in the diagnostic severity
    /// color).
    #[default]
    Primary,
    /// Secondary supporting context span.
    Secondary,
}

/// Whether the characters inside a [`LabeledSpan`] are displayed verbatim
/// (after control/bidi sanitization) or masked before rendering.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, EnumStr)]
#[bok(rename_all = "snake_case")]
pub enum SpanVisibility {
    /// Render the sanitized source slice normally.
    #[default]
    Visible,
    /// Replace the source slice with `<redacted>` prior to formatting.
    Redacted,
}

/// Named source text attached to a [`Diagnostic`] for snippet rendering.
#[derive(Clone, Debug, Eq, PartialEq, Builder, Getter)]
#[bok(builder(on(String, into)))]
pub struct SourceText {
    /// Origin label shown in snippet headers (typically a file path).
    name: String,
    /// Source excerpt text.
    text: String,
    /// 1-based line number of the first line in `text`.
    #[bok(default = 1)]
    line_start: usize,
    /// Additional byte ranges within `text` whose contents must be masked as
    /// `<redacted>` before rendering (such as secret values on unannotated
    /// context lines or parse errors).
    #[bok(default, each = "redacted_range")]
    redacted_ranges: Vec<Range<usize>>,
}

/// Annotated span pointing into a named [`SourceText`] or standalone origin.
#[derive(Clone, Debug, Eq, PartialEq, Builder, Getter, With)]
#[bok(
    on(Option<String>, default, into),
    on(Option<Text>, default, into),
    on(Option<_>, default),
    on(String, into),
    on(Text, into)
)]
pub struct LabeledSpan {
    /// Origin name matching a [`SourceText::name`] or file path.
    source: String,
    /// Byte range within the matching [`SourceText::text`].
    range: Option<Range<usize>>,
    /// 1-based line coordinate when already known or when no source text is
    /// attached.
    line: Option<usize>,
    /// 1-based column coordinate when already known.
    column: Option<usize>,
    /// Structured field breadcrumb (such as `server.port`).
    field: Option<String>,
    /// Primary or secondary highlight role.
    #[bok(default, getter(copy))]
    role: SpanRole,
    /// Human-facing semantic label displayed beneath the underlined span.
    label: Option<Text>,
    /// Whether this span's source slice should be masked as `<redacted>`.
    #[bok(default, getter(copy))]
    visibility: SpanVisibility,
}

/// Structured CLI diagnostic carrying a stable machine code, semantic [`Text`]
/// title, exit code, source excerpts, labeled spans, notes, helps, and causes.
///
/// Implements [`std::error::Error`] so handlers can return a `Diagnostic`
/// directly through `anyhow::Result` and have [`App`](crate::App) render it as
/// an underlined terminal snippet in pretty mode, as structured GFM Markdown
/// under `--format markdown`, and as a plain ANSI-free
/// [`ErrorBody`](crate::model::ErrorBody) in JSON mode.
#[derive(Clone, Debug, Eq, PartialEq, Builder, Getter, With)]
#[bok(
    on(Option<String>, default, into),
    on(Option<_>, default),
    on(Vec<Text>, default, iter, into),
    on(Vec<_>, default),
    on(String, into),
    on(Text, into)
)]
pub struct Diagnostic {
    /// Diagnostic severity (defaults to [`Severity::Error`]).
    #[bok(default, getter(copy))]
    severity: Severity,
    /// Stable dot-namespaced machine code (`<crate>.<domain>.<reason>`).
    code: String,
    /// Short lowercase semantic summary without trailing punctuation.
    title: Text,
    /// Non-zero process exit code (defaults to `1`).
    #[bok(default = NonZeroU8::MIN, getter(copy))]
    exit_code: NonZeroU8,
    /// Source excerpts referenced by [`Self::spans`].
    #[bok(each = "source")]
    sources: Vec<SourceText>,
    /// Annotated source spans in presentation order.
    #[bok(each = "span")]
    spans: Vec<LabeledSpan>,
    /// Factual context breadcrumbs rendered as `note:` lines.
    #[bok(each(name = "note", into))]
    notes: Vec<Text>,
    /// Concrete recovery steps rendered as `help:` lines.
    #[bok(each(name = "help", into))]
    helps: Vec<Text>,
    /// Structured cause chain preserved from underlying errors.
    #[bok(each(name = "cause", into))]
    causes: Vec<Text>,
    /// Optional documentation link for [`Self::code`].
    url: Option<String>,
}

impl Diagnostic {
    /// Project this diagnostic into a semantic [`Document`] preserving inline
    /// span [`Role`](crate::document::Role)s, hyperlinks, redacted source
    /// excerpts, and footer breadcrumbs.
    #[must_use]
    pub fn to_document(&self) -> Document {
        diagnostic_to_document(self)
    }

    /// Render this diagnostic as deterministic GFM Markdown without ANSI
    /// escape sequences.
    #[must_use]
    pub fn to_markdown(&self) -> String {
        self.to_document().to_markdown()
    }

    /// Render this diagnostic as deterministic GFM Markdown using explicit
    /// [`MarkdownOptions`].
    #[must_use]
    pub fn to_markdown_with(&self, options: MarkdownOptions) -> String {
        self.to_document().to_markdown_with(options)
    }

    /// Convert this diagnostic into a structured
    /// [`ErrorBody`](crate::model::ErrorBody) for JSON envelopes and non-snippet
    /// error paths, keeping all fields ANSI-free.
    #[must_use]
    pub fn to_error_body(&self, bin: &str) -> ErrorBody {
        let title = sanitize_text(&self.title.plain_text());
        let mut body = ErrorBody::new(bin, title.clone());
        let code = sanitize_text(&self.code);
        if !code.is_empty() {
            body = body.code(code);
        }
        if !self.causes.is_empty() {
            body = body.causes(
                self.causes
                    .iter()
                    .map(|cause| sanitize_text(&cause.plain_text())),
            );
        }
        if !self.spans.is_empty() {
            let problems = self.spans.iter().map(|span| {
                let (line, column) = self.resolve_span_coords(span);
                let message = span
                    .label()
                    .map_or_else(|| title.clone(), |label| sanitize_text(&label.plain_text()));
                let mut problem = InputProblem::new(sanitize_text(span.source()), message);
                if let Some(line) = line {
                    problem = problem.line(line);
                }
                if let Some(column) = column {
                    problem = problem.column(column);
                }
                if let Some(field) = span.field() {
                    problem = problem.field(sanitize_text(field));
                }
                problem
            });
            body = body.problems(problems);
        }
        body
    }

    /// Resolve 1-based `(line, column)` for `span`, preferring explicit
    /// coordinates and falling back to computing them from matching
    /// [`SourceText`].
    pub(crate) fn resolve_span_coords(&self, span: &LabeledSpan) -> (Option<usize>, Option<usize>) {
        if span.line().is_some() {
            (span.line(), span.column())
        } else {
            span.range()
                .zip(self.sources.iter().find(|src| src.name() == span.source()))
                .map_or((None, None), |(range, source)| {
                    let (line, column) = line_col(source.text(), range.start);
                    (
                        Some(line.saturating_sub(1) + source.line_start()),
                        Some(column),
                    )
                })
        }
    }

    /// Look up the first [`Diagnostic`] in an `anyhow::Error` chain, if any.
    #[cfg(feature = "app")]
    pub(crate) fn find(error: &anyhow::Error) -> Option<&Self> {
        error
            .downcast_ref::<Self>()
            .or_else(|| error.chain().find_map(|cause| cause.downcast_ref::<Self>()))
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.title)
    }
}

impl Error for Diagnostic {}

/// Compute 1-based `(line, column)` for byte `offset` in `text`.
pub(crate) fn line_col(text: &str, offset: usize) -> (usize, usize) {
    let clamped = text.floor_char_boundary(offset.min(text.len()));
    let prefix = text.get(..clamped).unwrap_or_default();
    let mut line = 1usize;
    let mut column = 1usize;
    for ch in prefix.chars() {
        if ch == '\n' {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }
    (line, column)
}
