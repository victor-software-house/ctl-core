//! Semantic [`Document`] projection for [`Diagnostic`], preserving inline
//! [`Role`]s, links, redacted/sanitized source excerpts, span locations, and
//! footer breadcrumbs.

use std::fmt::Write as _;

use super::{
    model::Diagnostic,
    render::prepare_sources,
    sanitize::{sanitize_rich_text, sanitize_text},
};
use crate::document::{CodeBlock, Document, Link, List, Role, Text};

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
        if !prepared.sanitized.text.is_empty() {
            doc = doc.code(CodeBlock::new("", prepared.sanitized.text.as_str()));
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
