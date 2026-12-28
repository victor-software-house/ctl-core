//! Interactive boolean [`Confirm`] prompt.

use ctl_term::Key;
use ctl_text::{BoxChars, Line, Span, Style};

use crate::output::render::prompt::widget::{
    FrameContext, NavigationMode, RailTone, ValueTone, Widget, WidgetStep,
};

/// Interactive confirmation prompt (`Yes` / `No` by default).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Confirm {
    prompt: String,
    selected: bool,
    yes_label: String,
    no_label: String,
    hint_override: Option<String>,
}

impl Confirm {
    /// Build a confirmation prompt defaulting to `Yes` (`true`).
    #[must_use]
    pub fn new(prompt: impl Into<String>) -> Self {
        Self {
            prompt: prompt.into(),
            selected: true,
            yes_label: "Yes".to_owned(),
            no_label: "No".to_owned(),
            hint_override: None,
        }
    }

    /// Start with `Yes` (`true`) selected.
    #[must_use]
    pub const fn default_yes(mut self) -> Self {
        self.selected = true;
        self
    }

    /// Start with `No` (`false`) selected.
    #[must_use]
    pub const fn default_no(mut self) -> Self {
        self.selected = false;
        self
    }

    /// Customise the displayed `Yes` and `No` option labels.
    #[must_use]
    pub fn labels(mut self, yes: impl Into<String>, no: impl Into<String>) -> Self {
        self.yes_label = yes.into();
        self.no_label = no.into();
        self
    }

    /// Replace the default bottom key-binding hint text.
    #[must_use]
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint_override = Some(hint.into());
        self
    }
}

impl Widget for Confirm {
    type Output = bool;

    fn render_active(&self, ctx: &FrameContext<'_>) -> Vec<Line> {
        let mut lines = ctx.header_active_lines(&self.prompt, None, RailTone::Active);

        let ((yes_glyph, yes_icon_style, yes_text_style), (no_glyph, no_icon_style, no_text_style)) =
            if self.selected {
                (
                    (
                        ctx.glyphs().radio_on_glyph(),
                        ctx.theme().done_style(),
                        ctx.theme().focused_style(),
                    ),
                    (
                        ctx.glyphs().radio_off_glyph(),
                        ctx.theme().rail_style(),
                        ctx.theme().muted_style(),
                    ),
                )
            } else {
                (
                    (
                        ctx.glyphs().radio_off_glyph(),
                        ctx.theme().rail_style(),
                        ctx.theme().muted_style(),
                    ),
                    (
                        ctx.glyphs().radio_on_glyph(),
                        ctx.theme().done_style(),
                        ctx.theme().focused_style(),
                    ),
                )
            };
        let mut choice = ctx.active_rail_prefix(RailTone::Active);
        choice.push(Span::new(yes_glyph, yes_icon_style));
        choice.push(Span::new(" ", Style::new()));
        choice.push(Span::new(&self.yes_label, yes_text_style));
        choice.push(Span::new("  /  ", ctx.theme().muted_style()));
        choice.push(Span::new(no_glyph, no_icon_style));
        choice.push(Span::new(" ", Style::new()));
        choice.push(Span::new(&self.no_label, no_text_style));
        if choice.width() <= ctx.width() {
            lines.push(choice);
        } else {
            let mut yes_row = ctx.active_rail_prefix(RailTone::Active);
            yes_row.push(Span::new(yes_glyph, yes_icon_style));
            yes_row.push(Span::new(" ", Style::new()));
            yes_row.push(Span::new(&self.yes_label, yes_text_style));
            let mut no_row = ctx.active_rail_prefix(RailTone::Active);
            no_row.push(Span::new(no_glyph, no_icon_style));
            no_row.push(Span::new(" ", Style::new()));
            no_row.push(Span::new(&self.no_label, no_text_style));
            lines.push(yes_row);
            lines.push(no_row);
        }

        if ctx.show_hints() {
            let sep = ctx.glyphs().separator_glyph();
            let default_hint = if ctx.box_chars() == BoxChars::Ascii {
                format!("left/right toggle {sep} y/n {sep} enter confirm")
            } else {
                format!("←→ toggle {sep} y/n {sep} ⏎ confirm")
            };
            let hint_text = self.hint_override.as_deref().unwrap_or(&default_hint);
            lines.extend(ctx.footer_hint_lines(hint_text, RailTone::Active));
        } else {
            lines.push(ctx.active_rail_end(RailTone::Active));
        }
        lines
    }

    fn render_submitted(&self, ctx: &FrameContext<'_>, value: &Self::Output) -> Vec<Line> {
        let label = if *value { &self.yes_label } else { &self.no_label };
        ctx.committed_summary(&self.prompt, label, ValueTone::Normal)
    }

    fn render_cancelled(&self, ctx: &FrameContext<'_>) -> Vec<Line> {
        ctx.cancelled_summary(&self.prompt)
    }

    fn handle_key(&mut self, key: Key, navigation: NavigationMode) -> WidgetStep<Self::Output> {
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "ctl_term::Key is non-exhaustive"
        )]
        match key {
            Key::Left | Key::Right | Key::Space | Key::Tab | Key::Char('h' | 'l') => {
                self.selected = !self.selected;
                WidgetStep::Continue
            }
            Key::Char('y' | 'Y') => {
                self.selected = true;
                WidgetStep::Continue
            }
            Key::Char('n' | 'N') => {
                self.selected = false;
                WidgetStep::Continue
            }
            Key::Enter => WidgetStep::Submit(self.selected),
            Key::BackTab if navigation == NavigationMode::AllowBack => WidgetStep::Back,
            Key::Escape | Key::Ctrl('c') | Key::Eof => WidgetStep::Cancel,
            _ => WidgetStep::Continue,
        }
    }
}
