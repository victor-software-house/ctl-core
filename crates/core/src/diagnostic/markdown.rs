//! Semantic [`Document`] projection for [`Diagnostic`], preserving inline
//! [`Role`](crate::document::Role)s, links, redacted/sanitized source excerpts,
//! span locations, and footer breadcrumbs.

use std::fmt;

use ctl_text::StrExt as _;

use super::{
    model::Diagnostic,
    render::{PreparedSource, prepare_sources},
    sanitize::{sanitize_rich_text, sanitize_text},
};
use crate::document::{Document, Link, Text, doc, text};

/// Number of surrounding context lines shown above and below an annotated span
/// in Markdown source excerpts.
const MARKDOWN_SNIPPET_CONTEXT_LINES: usize = 2;

/// Displayable `path[:line[:column]]` coordinate pair.
#[derive(Clone, Copy)]
struct SourceOrigin<'a> {
    path: &'a str,
    coords: (Option<usize>, Option<usize>),
}

impl fmt::Display for SourceOrigin<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.path)?;
        match self.coords {
            (Some(line), Some(column)) => write!(f, ":{line}:{column}"),
            (Some(line), None) => write!(f, ":{line}"),
            (None, Some(_) | None) => Ok(()),
        }
    }
}

/// Project `diagnostic` into a semantic [`Document`].
pub(super) fn diagnostic_to_document(diagnostic: &Diagnostic) -> Document {
    let (prepared_sources, orphan_origins) = prepare_sources(diagnostic);
    let has_footers = !diagnostic.causes().is_empty()
        || !diagnostic.notes().is_empty()
        || !diagnostic.helps().is_empty();

    doc! {
        p { (header_paragraph(diagnostic)) }

        @for prepared in &prepared_sources {
            p { code { #(first_origin(diagnostic, prepared)) } }
            @if let Some(excerpt) = extract_markdown_excerpt(diagnostic, prepared) {
                code_block(verbatim "") { excerpt }
            }
            @if !prepared.spans.is_empty() {
                ul {
                    @for (span_idx, _) in &prepared.spans {
                        @if let Some(span) = diagnostic.spans().get(*span_idx) {
                            li {
                                (span_bullet(
                                    SourceOrigin {
                                        path: &prepared.name,
                                        coords: diagnostic.resolve_span_coords(span),
                                    },
                                    span.label(),
                                ))
                            }
                        }
                    }
                }
            }
        }

        @if !orphan_origins.is_empty() {
            ul {
                @for orphan in &orphan_origins {
                    li {
                        (span_bullet(
                            SourceOrigin {
                                path: &orphan.path,
                                coords: (orphan.line, orphan.column),
                            },
                            diagnostic
                                .spans()
                                .get(orphan.span_idx)
                                .and_then(|span| span.label()),
                        ))
                    }
                }
            }
        }

        @if has_footers {
            ul {
                @for cause in diagnostic.causes() {
                    li { strong("caused by") ": " (sanitize_rich_text(cause)) }
                }
                @for note in diagnostic.notes() {
                    li { strong("note") ": " (sanitize_rich_text(note)) }
                }
                @for help in diagnostic.helps() {
                    li { strong("help") ": " (sanitize_rich_text(help)) }
                }
            }
        }
    }
}

fn first_origin<'a>(diagnostic: &Diagnostic, prepared: &'a PreparedSource) -> SourceOrigin<'a> {
    prepared
        .spans
        .first()
        .and_then(|(idx, _)| diagnostic.spans().get(*idx))
        .map_or(
            SourceOrigin {
                path: &prepared.name,
                coords: (None, None),
            },
            |span| SourceOrigin {
                path: &prepared.name,
                coords: diagnostic.resolve_span_coords(span),
            },
        )
}

fn header_paragraph(diagnostic: &Diagnostic) -> Text {
    let sev = diagnostic.severity().as_str();
    let code = sanitize_text(diagnostic.code());
    let link = diagnostic
        .url()
        .map(sanitize_text)
        .and_then(|raw| Link::new(raw).ok());
    let title = sanitize_rich_text(diagnostic.title());

    text! {
        strong(sev)
        @if !code.is_empty() {
            "["
            @match link {
                Some(url) => { link(url) { code(code.as_str()) } }
                None => { code(code.as_str()) }
            }
            "]"
        }
        ": "
        (title)
    }
}

fn span_bullet(origin: SourceOrigin<'_>, label: Option<&Text>) -> Text {
    text! {
        code { #(origin) }
        @if let Some(text) = label.filter(|value| !value.is_empty()) {
            ": " (sanitize_rich_text(text))
        }
    }
}

fn extract_markdown_excerpt(diagnostic: &Diagnostic, prepared: &PreparedSource) -> Option<String> {
    let text = prepared.sanitized.text.as_str();
    let lines: Vec<&str> = text.lines().collect();
    if lines.is_empty() {
        return None;
    }
    let mut line_starts = Vec::with_capacity(lines.len());
    let mut offset = 0usize;
    for segment in text.split_inclusive('\n') {
        line_starts.push(offset);
        offset += segment.len();
    }
    if line_starts.len() < lines.len() {
        line_starts.push(offset);
    }

    let last_line = lines.len().saturating_sub(1);
    let mut windows: Vec<(usize, usize)> = prepared
        .spans
        .iter()
        .filter_map(|(span_idx, _)| {
            diagnostic
                .spans()
                .get(*span_idx)
                .and_then(|span| span.range().cloned())
        })
        .map(|raw_range| {
            let remapped = prepared.sanitized.remap_span(raw_range);
            let start_byte = remapped.start.min(text.len());
            let end_byte = remapped
                .end
                .saturating_sub(1)
                .max(remapped.start)
                .min(text.len());
            let start_line = line_index_for_byte(&line_starts, start_byte).min(last_line);
            let end_line = line_index_for_byte(&line_starts, end_byte).min(last_line);
            (
                start_line.saturating_sub(MARKDOWN_SNIPPET_CONTEXT_LINES),
                end_line
                    .saturating_add(MARKDOWN_SNIPPET_CONTEXT_LINES)
                    .min(last_line),
            )
        })
        .collect();

    windows.sort_unstable();
    let mut merged: Vec<(usize, usize)> = Vec::with_capacity(windows.len());
    for (start, end) in windows {
        if let Some(prev) = merged.last_mut()
            && start <= prev.1.saturating_add(1)
        {
            prev.1 = prev.1.max(end);
        } else {
            merged.push((start, end));
        }
    }

    let mut selected: Vec<&str> = Vec::new();
    for (idx, (start, end)) in merged.into_iter().enumerate() {
        if idx > 0 {
            selected.push("...");
        }
        if let Some(slice) = lines.get(start..=end) {
            selected.extend_from_slice(slice);
        }
    }
    let excerpt = selected.join("\n");
    (!excerpt.is_blank()).then_some(excerpt)
}

fn line_index_for_byte(line_starts: &[usize], byte: usize) -> usize {
    match line_starts.binary_search(&byte) {
        Ok(idx) => idx,
        Err(next) => next.saturating_sub(1),
    }
}
