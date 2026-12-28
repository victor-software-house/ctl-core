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
use crate::{
    color::ColorMode,
    document::{Link, Role, Text},
    theme::Theme,
};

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
        DiagnosticStyle::Compact => render_compact(diagnostic, config, color),
        DiagnosticStyle::Full | DiagnosticStyle::NoGraphics => {
            render_snippets(diagnostic, config, color)
        }
    }
}

fn has_rich_styling(text: &Text, hyperlinks: HyperlinkSetting) -> bool {
    let links_on = hyperlinks == HyperlinkSetting::Enabled;
    text.spans().iter().any(|span| {
        !matches!(span.role(), Role::Plain | Role::LineBreak) || (links_on && span.link().is_some())
    })
}

fn render_inline_text(
    text: &Text,
    theme: Theme,
    default_role: Option<Role>,
    base_style: Style,
    hyperlinks: HyperlinkSetting,
    color: ColorDecision,
) -> String {
    let mut out = String::new();
    let has_base = base_style != Style::new();
    let links_on = hyperlinks == HyperlinkSetting::Enabled;
    let mut in_base = true;
    for span in text.spans() {
        if span.role() == Role::LineBreak {
            out.push('\n');
            continue;
        }
        let clean = sanitize_text(span.text());
        if clean.is_empty() {
            continue;
        }
        match color {
            ColorDecision::Plain => out.push_str(&clean),
            ColorDecision::Styled => {
                let link_url = links_on.then(|| span.link().map(Link::as_str)).flatten();
                if let Some(url) = link_url {
                    let _ = write!(out, "\x1b]8;;{url}\x1b\\");
                }
                let effective_role = match (span.role(), default_role) {
                    (Role::Plain, Some(role)) | (role, _) => role,
                };
                if effective_role == Role::Plain {
                    if !in_base && has_base {
                        let _ = write!(out, "{base_style}");
                        in_base = true;
                    }
                    out.push_str(&clean);
                } else {
                    let span_style = theme.role_style(effective_role);
                    if span_style == base_style {
                        if !in_base && has_base {
                            let _ = write!(out, "{base_style}");
                            in_base = true;
                        }
                        out.push_str(&clean);
                    } else {
                        let _ = write!(out, "{span_style}{clean}{span_style:#}");
                        in_base = false;
                    }
                }
                if link_url.is_some() {
                    out.push_str("\x1b]8;;\x1b\\");
                }
            }
        }
    }
    out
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

fn render_compact(
    diagnostic: &Diagnostic,
    config: DiagnosticRenderConfig,
    color: ColorDecision,
) -> String {
    let theme = config.theme();
    let hyperlinks = config.hyperlinks();
    let sev = diagnostic.severity();
    let label = sev.as_str();
    let code = sanitize_text(diagnostic.code());
    let title = render_inline_text(
        diagnostic.title(),
        theme,
        None,
        Style::new(),
        hyperlinks,
        color,
    );

    let mut out = String::new();
    let sev_style = severity_style(sev, theme);
    let url = (hyperlinks == HyperlinkSetting::Enabled)
        .then(|| diagnostic.url().map(sanitize_text))
        .flatten()
        .filter(|value| !value.is_empty());
    match color {
        ColorDecision::Styled => {
            let _ = write!(out, "{sev_style}{label}");
            if !code.is_empty() {
                if let Some(href) = url.as_deref() {
                    let _ = write!(out, "[\x1b]8;;{href}\x1b\\{code}\x1b]8;;\x1b\\]");
                } else {
                    let _ = write!(out, "[{code}]");
                }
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
        let text = render_inline_text(cause, theme, None, Style::new(), hyperlinks, color);
        push_footer_line(
            &mut out,
            "caused by",
            &text,
            theme.role_style(Role::Muted),
            color,
        );
    }
    for note in diagnostic.notes() {
        let text = render_inline_text(note, theme, None, Style::new(), hyperlinks, color);
        push_footer_line(
            &mut out,
            "note",
            &text,
            theme.role_style(Role::Heading),
            color,
        );
    }
    for help in diagnostic.helps() {
        let text = render_inline_text(help, theme, None, Style::new(), hyperlinks, color);
        push_footer_line(&mut out, "help", &text, theme.role_style(Role::Code), color);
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

pub(super) struct PreparedSource {
    pub(super) name: String,
    pub(super) line_start: usize,
    pub(super) sanitized: SanitizedSource,
    pub(super) spans: Vec<(usize, SpanRole)>,
}

pub(super) struct OrphanOrigin {
    pub(super) span_idx: usize,
    pub(super) path: String,
    pub(super) line: Option<usize>,
    pub(super) column: Option<usize>,
}

type RenderedLabels = Vec<Vec<(usize, SpanRole, Option<String>)>>;

fn render_snippet_labels(
    diagnostic: &Diagnostic,
    sources: &[PreparedSource],
    config: DiagnosticRenderConfig,
    color: ColorDecision,
) -> RenderedLabels {
    let theme = config.theme();
    let hyperlinks = config.hyperlinks();
    let primary_style = severity_style(diagnostic.severity(), theme);
    let secondary_style = theme.role_style(Role::Muted);
    sources
        .iter()
        .map(|prepared| {
            prepared
                .spans
                .iter()
                .map(|&(span_idx, role)| {
                    let base = match role {
                        SpanRole::Primary => primary_style,
                        SpanRole::Secondary => secondary_style,
                    };
                    let label = diagnostic
                        .spans()
                        .get(span_idx)
                        .and_then(|span| span.label())
                        .map(|text| render_inline_text(text, theme, None, base, hyperlinks, color));
                    (span_idx, role, label)
                })
                .collect()
        })
        .collect()
}

fn append_snippet_sources<'a>(
    mut group: Group<'a>,
    diagnostic: &Diagnostic,
    prepared_sources: &'a [PreparedSource],
    rendered_labels: &'a [Vec<(usize, SpanRole, Option<String>)>],
    orphan_origins: &'a [OrphanOrigin],
) -> Group<'a> {
    for (prepared, labels) in prepared_sources.iter().zip(rendered_labels) {
        let mut snippet = Snippet::source(prepared.sanitized.text.as_str())
            .path(prepared.name.as_str())
            .line_start(prepared.line_start);
        for (span_idx, role, label) in labels {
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

    for orphan in orphan_origins {
        let mut origin = Origin::path(orphan.path.as_str());
        if let Some(line) = orphan.line {
            origin = origin.line(line);
            if let Some(column) = orphan.column {
                origin = origin.char_column(column);
            }
        }
        group = group.element(origin);
    }
    group
}

fn render_snippets(
    diagnostic: &Diagnostic,
    config: DiagnosticRenderConfig,
    color: ColorDecision,
) -> String {
    let theme = config.theme();
    let hyperlinks = config.hyperlinks();
    let rich_title =
        color == ColorDecision::Styled && has_rich_styling(diagnostic.title(), hyperlinks);
    let title_text = if rich_title {
        render_inline_text(
            diagnostic.title(),
            theme,
            Some(Role::Strong),
            Style::new(),
            hyperlinks,
            color,
        )
    } else {
        render_inline_text(
            diagnostic.title(),
            theme,
            None,
            theme.role_style(Role::Strong),
            hyperlinks,
            color,
        )
    };
    let code_text = sanitize_text(diagnostic.code());
    let url_text = diagnostic.url().map(sanitize_text);

    let level = to_level(diagnostic.severity());
    let mut title = if rich_title {
        level.secondary_title(title_text.as_str())
    } else {
        level.primary_title(title_text.as_str())
    };
    if !code_text.is_empty() {
        title = title.id(code_text.as_str());
        if let Some(url) = url_text.as_deref()
            && !url.is_empty()
        {
            title = title.id_url(url);
        }
    }

    let (prepared_sources, orphan_origins) = prepare_sources(diagnostic);
    let rendered_labels = render_snippet_labels(diagnostic, &prepared_sources, config, color);
    let sanitized_causes: Vec<String> = diagnostic
        .causes()
        .iter()
        .map(|cause| {
            format!(
                "caused by: {}",
                render_inline_text(cause, theme, None, Style::new(), hyperlinks, color)
            )
        })
        .collect();
    let sanitized_notes: Vec<String> = diagnostic
        .notes()
        .iter()
        .map(|note| render_inline_text(note, theme, None, Style::new(), hyperlinks, color))
        .collect();
    let sanitized_helps: Vec<String> = diagnostic
        .helps()
        .iter()
        .map(|help| render_inline_text(help, theme, None, Style::new(), hyperlinks, color))
        .collect();

    let mut group = append_snippet_sources(
        Group::with_title(title),
        diagnostic,
        &prepared_sources,
        &rendered_labels,
        &orphan_origins,
    );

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

pub(super) fn prepare_sources(diagnostic: &Diagnostic) -> (Vec<PreparedSource>, Vec<OrphanOrigin>) {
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
                span_idx: index,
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
                    Some((idx, span.role()))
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
