//! Optional `nishiki` syntax highlighting for
//! [`CodeBlock`](crate::document::CodeBlock).

use ctl_text::anstyle::{Color as AnsiColor, RgbColor};
use ctl_text::unsafe_chars::{Keep, strip_unsafe};
use ctl_text::{Line, Span as StyledSpan, Style as CtlStyle};
use nishiki::{FontStyle, Highlighter, Language, State, Style as NishikiStyle, themes};

/// Highlight `source` for `language` using the pre-baked `nishiki` theme named
/// `theme_name`, returning styled [`ctl_text::Line`] values ready for
/// `ctl-term` encoding.
///
/// Returns `None` when `language` is not compiled into `nishiki` or
/// `theme_name` is unknown, letting the caller fall back to plain preformatted
/// lines.
pub(super) fn highlight_lines(language: &str, source: &str, theme_name: &str) -> Option<Vec<Line>> {
    let lang = Language::from_name(language)?;
    let theme = themes::by_name(theme_name)?;
    let kept = strip_unsafe(source, Keep::NewlineAndTab);
    let kept = kept.trim_end_matches('\n');
    if kept.is_empty() {
        return Some(Vec::new());
    }

    let mut highlighter = Highlighter::new(lang);
    let mut state = State::default();
    let mut tokens = Vec::new();
    let mut out = Vec::new();

    for raw_line in kept.split('\n') {
        tokens.clear();
        let _ = highlighter.line(raw_line, &mut state, &mut tokens);
        let mut line = Line::new();
        let mut start = 0usize;
        for token in &tokens {
            let end = token.end().min(raw_line.len());
            if end > start
                && let Some(slice) = raw_line.get(start..end)
            {
                let style = to_ctl_style(highlighter.style(&theme, token.stack()));
                line.push(StyledSpan::new(slice, style));
                start = end;
            }
        }
        if start < raw_line.len()
            && let Some(rest) = raw_line.get(start..)
        {
            line.push(StyledSpan::new(rest, CtlStyle::new()));
        }
        out.push(line);
    }

    Some(out)
}

fn to_ctl_style(style: NishikiStyle) -> CtlStyle {
    let mut out = CtlStyle::new();
    if style.foreground.a != 0 {
        out = out.fg_color(Some(AnsiColor::Rgb(RgbColor(
            style.foreground.r,
            style.foreground.g,
            style.foreground.b,
        ))));
    }
    if style.font.contains(FontStyle::BOLD) {
        out = out.bold();
    }
    if style.font.contains(FontStyle::ITALIC) {
        out = out.italic();
    }
    if style.font.contains(FontStyle::UNDERLINE) {
        out = out.underline();
    }
    if style.font.contains(FontStyle::STRIKETHROUGH) {
        out = out.strikethrough();
    }
    out
}
