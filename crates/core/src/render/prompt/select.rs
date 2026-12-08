//! Single-choice [`Select`] prompt and shared [`Choice`] item model.

use ctl_term::Key;
use ctl_text::{Line, Span, Style};

use super::error::PromptError;
use super::widget::{FrameContext, NavigationMode, RailTone, ValueTone, Widget, WidgetStep};

/// One selectable option for [`Select`] and
/// [`MultiSelect`](crate::prompt::MultiSelect).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Choice<T> {
    value: T,
    label: String,
    hint: Option<String>,
    preselected: bool,
}

impl<T> Choice<T> {
    /// Build a choice carrying `value` and displayed as `label`.
    #[must_use]
    pub fn new(value: T, label: impl Into<String>) -> Self {
        Self {
            value,
            label: label.into(),
            hint: None,
            preselected: false,
        }
    }

    /// Attach a muted secondary hint displayed beside the label.
    #[must_use]
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// Mark this choice as initially checked in a multi-select prompt.
    #[must_use]
    pub const fn preselected(mut self) -> Self {
        self.preselected = true;
        self
    }

    /// Borrow the typed value carried by this choice.
    #[must_use]
    pub const fn value(&self) -> &T {
        &self.value
    }

    /// The primary display label.
    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }

    /// The optional muted hint text.
    #[must_use]
    pub fn hint_text(&self) -> Option<&str> {
        self.hint.as_deref()
    }

    /// Whether this choice starts selected in a multi-select prompt.
    #[must_use]
    pub const fn is_preselected(&self) -> bool {
        self.preselected
    }

    /// Consume this choice and return its typed value.
    #[must_use]
    pub fn into_value(self) -> T {
        self.value
    }
}

/// Interactive single-choice selection prompt with scrolling viewport support.
#[derive(Clone, Debug)]
pub struct Select<T> {
    prompt: String,
    choices: Vec<Choice<T>>,
    cursor: usize,
    hint_override: Option<String>,
}

impl<T> Select<T> {
    /// Build a single-choice prompt with `prompt` text and `choices`.
    #[must_use]
    pub fn new(prompt: impl Into<String>, choices: Vec<Choice<T>>) -> Self {
        Self {
            prompt: prompt.into(),
            choices,
            cursor: 0,
            hint_override: None,
        }
    }

    /// Start with focus on choice `index`, clamped to the last valid item.
    #[must_use]
    pub fn initial(mut self, index: usize) -> Self {
        if !self.choices.is_empty() {
            self.cursor = index.min(self.choices.len() - 1);
        }
        self
    }

    /// Replace the default bottom key-binding hint text.
    #[must_use]
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint_override = Some(hint.into());
        self
    }

    /// Currently focused index.
    #[must_use]
    pub const fn focused(&self) -> usize {
        self.cursor
    }
}

impl<T: Clone> Widget for Select<T> {
    type Output = T;

    fn check_ready(&self) -> Result<(), PromptError> {
        if self.choices.is_empty() {
            return Err(PromptError::EmptyChoices);
        }
        Ok(())
    }

    fn render_active(&self, ctx: &FrameContext<'_>) -> Vec<Line> {
        let mut lines = Vec::new();
        lines.push(ctx.header_active(&self.prompt, None, RailTone::Active));

        let (start, end) = viewport_range(self.choices.len(), self.cursor, ctx.max_visible());
        if start > 0 {
            let mut up = ctx.active_rail_prefix(RailTone::Active);
            up.push(Span::new(
                format!("↑ {start} more"),
                ctx.theme().muted_style(),
            ));
            lines.push(up);
        }

        let label_column = hint_column_width(&self.choices);
        for (index, choice) in self.choices.iter().enumerate().take(end).skip(start) {
            let focused = index == self.cursor;
            let (glyph, glyph_style, label_style) = if focused {
                (
                    ctx.glyphs().radio_on_glyph(),
                    ctx.theme().done_style(),
                    ctx.theme().focused_style(),
                )
            } else {
                (
                    ctx.glyphs().radio_off_glyph(),
                    ctx.theme().rail_style(),
                    ctx.theme().muted_style(),
                )
            };
            let mut row = ctx.active_rail_prefix(RailTone::Active);
            row.push(Span::new(glyph, glyph_style));
            row.push(Span::new(" ", Style::new()));
            let label_span = Span::new(choice.label(), label_style);
            let pad = usize::from(label_column.saturating_sub(label_span.width()));
            row.push(label_span);
            if let Some(hint) = choice.hint_text() {
                if pad > 0 {
                    row.push(Span::new(" ".repeat(pad), Style::new()));
                }
                row.push(Span::new(
                    format!("  {} {hint}", ctx.glyphs().separator_glyph()),
                    ctx.theme().muted_style(),
                ));
            }
            lines.push(row);
        }

        if end < self.choices.len() {
            let remaining = self.choices.len() - end;
            let mut down = ctx.active_rail_prefix(RailTone::Active);
            down.push(Span::new(
                format!("↓ {remaining} more"),
                ctx.theme().muted_style(),
            ));
            lines.push(down);
        }

        if ctx.show_hints() {
            let default_hint = format!("↑↓ move {} ⏎ select", ctx.glyphs().separator_glyph());
            let hint_text = self.hint_override.as_deref().unwrap_or(&default_hint);
            lines.push(ctx.footer_hint_line(hint_text, RailTone::Active));
        } else {
            lines.push(ctx.active_rail_end(RailTone::Active));
        }
        lines
    }

    fn render_submitted(&self, ctx: &FrameContext<'_>, _value: &Self::Output) -> Vec<Line> {
        let label = self.choices.get(self.cursor).map_or("", Choice::label);
        ctx.committed_summary(&self.prompt, label, ValueTone::Normal)
    }

    fn render_cancelled(&self, ctx: &FrameContext<'_>) -> Vec<Line> {
        ctx.cancelled_summary(&self.prompt)
    }

    fn handle_key(&mut self, key: Key, navigation: NavigationMode) -> WidgetStep<Self::Output> {
        let len = self.choices.len();
        if len == 0 {
            return WidgetStep::Cancel;
        }
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "ctl_term::Key is non-exhaustive"
        )]
        match key {
            Key::Up | Key::Char('k') => {
                self.cursor = if self.cursor == 0 { len - 1 } else { self.cursor - 1 };
                WidgetStep::Continue
            }
            Key::Down | Key::Char('j') => {
                self.cursor = (self.cursor + 1) % len;
                WidgetStep::Continue
            }
            Key::Home => {
                self.cursor = 0;
                WidgetStep::Continue
            }
            Key::End => {
                self.cursor = len - 1;
                WidgetStep::Continue
            }
            Key::PageUp => {
                self.cursor = self.cursor.saturating_sub(5);
                WidgetStep::Continue
            }
            Key::PageDown => {
                self.cursor = (self.cursor + 5).min(len - 1);
                WidgetStep::Continue
            }
            Key::Enter => WidgetStep::Submit(self.choices[self.cursor].value().clone()),
            Key::BackTab if navigation == NavigationMode::AllowBack => WidgetStep::Back,
            Key::Escape | Key::Ctrl('c') | Key::Eof => WidgetStep::Cancel,
            _ => WidgetStep::Continue,
        }
    }
}

/// Compute the `[start, end)` visible window around `cursor` for `total` rows.
pub(super) fn viewport_range(total: usize, cursor: usize, max_visible: usize) -> (usize, usize) {
    let window = max_visible.max(1);
    if total <= window {
        return (0, total);
    }
    let half = window / 2;
    let start = cursor.saturating_sub(half).min(total - window);
    (start, start + window)
}

/// Target label column width used to align choice hints across rows without
/// shifting as the viewport scrolls.
pub(super) fn hint_column_width<T>(choices: &[Choice<T>]) -> u16 {
    const MAX_ALIGNED_LABEL: u16 = 28;
    if !choices.iter().any(|choice| choice.hint_text().is_some()) {
        return 0;
    }
    choices
        .iter()
        .map(|choice| Span::new(choice.label(), Style::new()).width())
        .max()
        .unwrap_or(0)
        .min(MAX_ALIGNED_LABEL)
}
