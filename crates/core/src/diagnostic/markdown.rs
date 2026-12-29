//! Semantic [`Document`] projection for [`Diagnostic`], preserving inline
//! [`Role`]s, links, redacted/sanitized source excerpts, span locations, and
//! footer breadcrumbs.

use std::fmt::Write as _;

use super::{
    model::Diagnostic,
    render::{PreparedSource, prepare_sources},
    sanitize::{sanitize_rich_text, sanitize_text},
};
use crate::document::{CodeBlock, Document, Link, List, Role, Text};

/// Number of surrounding context lines shown above and below an annotated span
/// in Markdown source excerpts.
const MARKDOWN_SNIPPET_CONTEXT_LINES: usize = 2;

/// Maximum number of lines emitted when a source has no byte-range spans.
const MARKDOWN_MAX_UNANNOTATED_LINES: usize = 24;

/// Project `diagnostic` into a semantic [`Document`].
pub(super) fn diagnostic_to_document(diagnostic: &Diagnostic) -> Document {
    let mut doc = Document::new().paragraph(header_paragraph(diagnostic));
    let (prepared_sources, orphan_origins) = prepare_sources(diagnostic);

    for prepared in &prepared_sources {
        let first_loc = prepared.spans.first().and_then(|(idx, _)| {
            diagnostic
                .spans()
                .get(*idx)
                .map(|span| format_origin(&prepared.name, diagnostic.resolve_span_coords(span)))
        });
        doc = doc.paragraph(Text::new().code(first_loc.unwrap_or_else(|| prepared.name.clone())));
        let excerpt = extract_markdown_excerpt(diagnostic, prepared);
        if !excerpt.is_empty() {
            doc = doc.code(CodeBlock::new("", excerpt));
        }
        let mut entries = List::bullets();
        let mut has_entries = false;
        for (idx, _) in &prepared.spans {
            if let Some(span) = diagnostic.spans().get(*idx) {
                let loc = format_origin(&prepared.name, diagnostic.resolve_span_coords(span));
                entries = entries.entry(span_bullet(loc, span.label()));
                has_entries = true;
            }
        }
        if has_entries {
            doc = doc.list(entries);
        }
    }

    if !orphan_origins.is_empty() {
        let mut entries = List::bullets();
        for orphan in &orphan_origins {
            let loc = format_origin(&orphan.path, (orphan.line, orphan.column));
            let label = diagnostic
                .spans()
                .get(orphan.span_idx)
                .and_then(|span| span.label());
            entries = entries.entry(span_bullet(loc, label));
        }
        doc = doc.list(entries);
    }

    if let Some(footers) = footer_list(diagnostic) {
        doc = doc.list(footers);
    }
    doc
}

fn header_paragraph(diagnostic: &Diagnostic) -> Text {
    let sev = diagnostic.severity().as_str();
    let code = sanitize_text(diagnostic.code());
    let mut header = Text::new().strong(sev);
    if !code.is_empty() {
        header = header.text("[");
        if let Some(link) = diagnostic
            .url()
            .map(sanitize_text)
            .and_then(|raw| Link::new(raw).ok())
        {
            header = header.link(Role::Code, code, link);
        } else {
            header = header.code(code);
        }
        header = header.text("]");
    }
    header
        .text(": ")
        .append(sanitize_rich_text(diagnostic.title()))
}

fn span_bullet(location: String, label: Option<&Text>) -> Text {
    let mut line = Text::new().code(location);
    if let Some(text) = label
        && !text.is_empty()
    {
        line = line.text(": ").append(sanitize_rich_text(text));
    }
    line
}

fn footer_list(diagnostic: &Diagnostic) -> Option<List> {
    let mut footers = List::bullets();
    let mut has_footers = false;
    for cause in diagnostic.causes() {
        footers = footers.entry(
            Text::new()
                .strong("caused by")
                .text(": ")
                .append(sanitize_rich_text(cause)),
        );
        has_footers = true;
    }
    for note in diagnostic.notes() {
        footers = footers.entry(
            Text::new()
                .strong("note")
                .text(": ")
                .append(sanitize_rich_text(note)),
        );
        has_footers = true;
    }
    for help in diagnostic.helps() {
        footers = footers.entry(
            Text::new()
                .strong("help")
                .text(": ")
                .append(sanitize_rich_text(help)),
        );
        has_footers = true;
    }
    has_footers.then_some(footers)
}

fn extract_markdown_excerpt(diagnostic: &Diagnostic, prepared: &PreparedSource) -> String {
    let text = prepared.sanitized.text.as_str();
    let lines: Vec<&str> = text.lines().collect();
    if lines.is_empty() {
        return String::new();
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
    let mut windows: Vec<(usize, usize)> = Vec::new();
    for (span_idx, _) in &prepared.spans {
        let Some(span) = diagnostic.spans().get(*span_idx) else {
            continue;
        };
        if let Some(raw_range) = span.range().cloned() {
            let remapped = prepared.sanitized.remap_span(raw_range);
            let start_byte = remapped.start.min(text.len());
            let end_byte = remapped
                .end
                .saturating_sub(1)
                .max(remapped.start)
                .min(text.len());
            let start_line = line_index_for_byte(&line_starts, start_byte).min(last_line);
            let end_line = line_index_for_byte(&line_starts, end_byte).min(last_line);
            windows.push((
                start_line.saturating_sub(MARKDOWN_SNIPPET_CONTEXT_LINES),
                end_line
                    .saturating_add(MARKDOWN_SNIPPET_CONTEXT_LINES)
                    .min(last_line),
            ));
        } else if let Some(rel_line) = diagnostic
            .resolve_span_coords(span)
            .0
            .and_then(|line| line.checked_sub(prepared.line_start))
            .filter(|line| *line <= last_line)
        {
            windows.push((
                rel_line.saturating_sub(MARKDOWN_SNIPPET_CONTEXT_LINES),
                rel_line
                    .saturating_add(MARKDOWN_SNIPPET_CONTEXT_LINES)
                    .min(last_line),
            ));
        }
    }

    if windows.is_empty() {
        let cap = lines.len().min(MARKDOWN_MAX_UNANNOTATED_LINES);
        let mut selected: Vec<&str> = lines.get(..cap).unwrap_or_default().to_vec();
        if cap < lines.len() {
            selected.push("...");
        }
        selected.join("\n")
    } else {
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
        selected.join("\n")
    }
}

fn line_index_for_byte(line_starts: &[usize], byte: usize) -> usize {
    match line_starts.binary_search(&byte) {
        Ok(idx) => idx,
        Err(next) => next.saturating_sub(1),
    }
}

fn format_origin(path: &str, coords: (Option<usize>, Option<usize>)) -> String {
    let mut out = path.to_owned();
    if let Some(line) = coords.0 {
        let _ = write!(out, ":{line}");
        if let Some(column) = coords.1 {
            let _ = write!(out, ":{column}");
        }
    }
    out
}
