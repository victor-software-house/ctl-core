//! `annotate-snippets` terminal renderer wired to `ctl-core`'s active
//! [`Theme`](crate::Theme), width, and color policy.

use std::fmt::Write as _;

use annotate_snippets::{
    AnnotationKind, Group, Level, Origin, Renderer, Snippet,
    renderer::{DecorStyle, Style},
};

use super::{
    format::{DiagnosticDecor, DiagnosticRenderConfig, DiagnosticStyle, HyperlinkSetting},
    model::{Diagnostic, Severity, SourceText, SpanRole, SpanVisibility},
    sanitize::{SanitizedSource, sanitize_text},
};
use crate::{color::ColorMode, document::Role, theme::Theme};

/// Resolved ANSI styling decision for a diagnostic render.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ColorDecision {
    Plain,
    Styled,
}

/// Render `diagnostic` to terminal text according to `config`.
///
/// Obeys `NO_COLOR`, `CLICOLOR`, `CLICOLOR_FORCE`, and `FORCE_COLOR` when
/// `config.color()` is [`ColorMode::Auto`]. Emits zero ANSI escape sequences
/// when color is disabled or [`ColorMode::Never`] is selected.
#[must_use]
pub fn render_diagnostic(diagnostic: &Diagnostic, config: DiagnosticRenderConfig) -> String {
    let color = resolve_color(config.color());
    render_diagnostic_with_style(diagnostic, config, color)
}

/// Render `diagnostic` with an already-resolved color decision (used by
/// [`Sink`](crate::format::Sink) after consulting the target stream).
#[must_use]
pub(crate) fn render_diagnostic_with_style(
    diagnostic: &Diagnostic,
    config: DiagnosticRenderConfig,
    color: ColorDecision,
) -> String {
    match config.style() {
        DiagnosticStyle::Compact => render_compact(diagnostic, config.theme(), color),
        DiagnosticStyle::Full | DiagnosticStyle::NoGraphics => {
            render_snippets(diagnostic, config, color)
        }
    }
}

fn resolve_color(mode: ColorMode) -> ColorDecision {
    match mode {
        ColorMode::Always => ColorDecision::Styled,
        ColorMode::Never => ColorDecision::Plain,
        ColorMode::Auto => {
            #[cfg(feature = "view")]
            {
                use ctl_term::{Console, DetectOptions, Stream};

                if Console::from_process(Stream::Stderr, mode.into(), DetectOptions::default())
                    .terminal()
                    .color()
                    .is_some()
                {
                    ColorDecision::Styled
                } else {
                    ColorDecision::Plain
                }
            }
            #[cfg(not(feature = "view"))]
            {
                env_color_auto()
            }
        }
    }
}

#[cfg(not(feature = "view"))]
fn env_color_auto() -> ColorDecision {
    use std::env;

    let non_empty = |key: &str| env::var(key).ok().is_some_and(|val| !val.is_empty());
    let forced = |key: &str| {
        env::var(key)
            .ok()
            .is_some_and(|val| !val.is_empty() && val != "0")
    };
    if non_empty("NO_COLOR") || env::var("CLICOLOR").ok().as_deref() == Some("0") {
        return ColorDecision::Plain;
    }
    if forced("CLICOLOR_FORCE") || forced("FORCE_COLOR") {
        ColorDecision::Styled
    } else {
        ColorDecision::Plain
    }
}

fn render_compact(diagnostic: &Diagnostic, theme: Theme, color: ColorDecision) -> String {
    let sev = diagnostic.severity();
    let label = sev.to_string();
    let code = sanitize_text(diagnostic.code());
    let title = sanitize_text(diagnostic.title());

    let mut out = String::new();
    let sev_style = severity_style(sev, theme);
    match color {
        ColorDecision::Styled => {
            let _ = write!(out, "{sev_style}{label}");
            if !code.is_empty() {
                let _ = write!(out, "[{code}]");
            }
            let _ = write!(out, "{sev_style:#}: {title}");
        }
        ColorDecision::Plain => {
            let _ = write!(out, "{label}");
            if !code.is_empty() {
                let _ = write!(out, "[{code}]");
            }
            let _ = write!(out, ": {title}");
        }
    }

    if let Some(first) = diagnostic.spans().first() {
        let origin = sanitize_text(first.source());
        let (line, column) = diagnostic.resolve_span_coords(first);
        let _ = write!(out, " ({origin}");
        if let Some(line) = line {
            let _ = write!(out, ":{line}");
            if let Some(column) = column {
                let _ = write!(out, ":{column}");
            }
        }
        out.push(')');
    }
    out.push('\n');

    for cause in diagnostic.causes() {
        push_footer_line(
            &mut out,
            "caused by",
            &sanitize_text(cause),
            theme.role_style(Role::Muted),
            color,
        );
    }
    for note in diagnostic.notes() {
        push_footer_line(
            &mut out,
            "note",
            &sanitize_text(note),
            theme.role_style(Role::Heading),
            color,
        );
    }
    for help in diagnostic.helps() {
        push_footer_line(
            &mut out,
            "help",
            &sanitize_text(help),
            theme.role_style(Role::Code),
            color,
        );
    }
    out
}

fn push_footer_line(out: &mut String, tag: &str, text: &str, style: Style, color: ColorDecision) {
    match color {
        ColorDecision::Styled => {
            let _ = writeln!(out, "  {style}{tag}{style:#}: {text}");
        }
        ColorDecision::Plain => {
            let _ = writeln!(out, "  {tag}: {text}");
        }
    }
}

struct PreparedSource {
    name: String,
    line_start: usize,
    sanitized: SanitizedSource,
    spans: Vec<(usize, SpanRole, Option<String>)>,
}

struct OrphanOrigin {
    path: String,
    line: Option<usize>,
    column: Option<usize>,
}

fn render_snippets(
    diagnostic: &Diagnostic,
    config: DiagnosticRenderConfig,
    color: ColorDecision,
) -> String {
    let title_text = sanitize_text(diagnostic.title());
    let code_text = sanitize_text(diagnostic.code());
    let url_text = diagnostic.url().map(sanitize_text);

    let mut title = to_level(diagnostic.severity()).primary_title(title_text.as_str());
    if !code_text.is_empty() {
        title = title.id(code_text.as_str());
        if let Some(url) = url_text.as_deref()
            && !url.is_empty()
        {
            title = title.id_url(url);
        }
    }

    let (prepared_sources, orphan_origins) = prepare_sources(diagnostic);
    let sanitized_causes: Vec<String> = diagnostic
        .causes()
        .iter()
        .map(|cause| format!("caused by: {}", sanitize_text(cause)))
        .collect();
    let sanitized_notes: Vec<String> = diagnostic
        .notes()
        .iter()
        .map(|note| sanitize_text(note))
        .collect();
    let sanitized_helps: Vec<String> = diagnostic
        .helps()
        .iter()
        .map(|help| sanitize_text(help))
        .collect();

    let mut group = Group::with_title(title);
    for prepared in &prepared_sources {
        let mut snippet = Snippet::source(prepared.sanitized.text.as_str())
            .path(prepared.name.as_str())
            .line_start(prepared.line_start);
        for (span_idx, role, label) in &prepared.spans {
            if let Some(raw_span) = diagnostic
                .spans()
                .get(*span_idx)
                .and_then(|item| item.range().cloned())
            {
                let remapped = prepared.sanitized.remap_span(raw_span);
                let kind = match role {
                    SpanRole::Primary => AnnotationKind::Primary,
                    SpanRole::Secondary => AnnotationKind::Context,
                };
                let mut annotation = kind.span(remapped);
                if let Some(label_text) = label.as_deref() {
                    annotation = annotation.label(label_text);
                }
                snippet = snippet.annotation(annotation);
            }
        }
        group = group.element(snippet);
    }

    for orphan in &orphan_origins {
        let mut origin = Origin::path(orphan.path.as_str());
        if let Some(line) = orphan.line {
            origin = origin.line(line);
            if let Some(column) = orphan.column {
                origin = origin.char_column(column);
            }
        }
        group = group.element(origin);
    }

    for cause in &sanitized_causes {
        group = group.element(Level::NOTE.message(cause.as_str()));
    }
    for note in &sanitized_notes {
        group = group.element(Level::NOTE.message(note.as_str()));
    }
    for help in &sanitized_helps {
        group = group.element(Level::HELP.message(help.as_str()));
    }

    let renderer = build_renderer(config, color);
    let mut output = renderer.render(&[group]);
    if !output.ends_with('\n') {
        output.push('\n');
    }
    output
}

fn prepare_sources(diagnostic: &Diagnostic) -> (Vec<PreparedSource>, Vec<OrphanOrigin>) {
    let mut grouped_indices: Vec<(&SourceText, Vec<usize>)> = Vec::new();
    let mut orphans: Vec<OrphanOrigin> = Vec::new();

    for (index, span) in diagnostic.spans().iter().enumerate() {
        let matched = span.range().and_then(|_| {
            diagnostic
                .sources()
                .iter()
                .find(|src| src.name() == span.source())
        });
        if let Some(source) = matched {
            if let Some((_, list)) = grouped_indices
                .iter_mut()
                .find(|(existing, _)| existing.name() == source.name())
            {
                list.push(index);
            } else {
                grouped_indices.push((source, vec![index]));
            }
        } else {
            let (line, column) = diagnostic.resolve_span_coords(span);
            orphans.push(OrphanOrigin {
                path: sanitize_text(span.source()),
                line,
                column,
            });
        }
    }

    let prepared = grouped_indices
        .into_iter()
        .map(|(source, indices)| {
            let mut redacted: Vec<_> = source.redacted_ranges().to_vec();
            redacted.extend(
                indices
                    .iter()
                    .filter_map(|idx| diagnostic.spans().get(*idx))
                    .filter(|span| span.visibility() == SpanVisibility::Redacted)
                    .filter_map(|span| span.range().cloned()),
            );
            let sanitized = SanitizedSource::from_raw(source.text(), &redacted);
            let spans = indices
                .into_iter()
                .filter_map(|idx| {
                    let span = diagnostic.spans().get(idx)?;
                    let label = span.label().map(sanitize_text);
                    Some((idx, span.role(), label))
                })
                .collect();
            PreparedSource {
                name: sanitize_text(source.name()),
                line_start: source.line_start().max(1),
                sanitized,
                spans,
            }
        })
        .collect();

    (prepared, orphans)
}

fn build_renderer(config: DiagnosticRenderConfig, color: ColorDecision) -> Renderer {
    let decor = match config.decor() {
        DiagnosticDecor::Unicode => DecorStyle::Unicode,
        DiagnosticDecor::Ascii => DecorStyle::Ascii,
    };
    let no_graphics = config.style() == DiagnosticStyle::NoGraphics;
    let width = config.resolved_width();
    match color {
        ColorDecision::Plain => Renderer::plain()
            .decor_style(decor)
            .term_width(width)
            .no_graphics(no_graphics),
        ColorDecision::Styled => {
            let theme = config.theme();
            let hyperlinks = config.hyperlinks() == HyperlinkSetting::Enabled;
            Renderer::styled()
                .decor_style(decor)
                .term_width(width)
                .no_graphics(no_graphics)
                .hyperlink(hyperlinks)
                .error(theme.role_style(Role::Error))
                .warning(theme.role_style(Role::Warning))
                .info(theme.role_style(Role::Heading))
                .note(theme.role_style(Role::Heading))
                .help(theme.role_style(Role::Code))
                .line_num(theme.role_style(Role::Muted))
                .emphasis(theme.role_style(Role::Strong))
                .context(theme.role_style(Role::Muted))
        }
    }
}

const fn to_level(severity: Severity) -> Level<'static> {
    match severity {
        Severity::Error => Level::ERROR,
        Severity::Warning => Level::WARNING,
        Severity::Note => Level::NOTE,
        Severity::Help => Level::HELP,
    }
}

const fn severity_style(severity: Severity, theme: Theme) -> Style {
    match severity {
        Severity::Error => theme.role_style(Role::Error),
        Severity::Warning => theme.role_style(Role::Warning),
        Severity::Note => theme.role_style(Role::Heading),
        Severity::Help => theme.role_style(Role::Code),
    }
}
