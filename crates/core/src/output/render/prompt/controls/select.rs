//! Single-choice [`Select`] prompt and shared [`Choice`] item model.

use std::num::NonZeroUsize;

use ctl_term::Key;
use ctl_text::{BoxChars, Line, Span, Style};

use super::super::error::PromptError;
use super::super::widget::{FrameContext, NavigationMode, RailTone, ValueTone, Widget, WidgetStep};

/// One selectable option for [`Select`] and
/// [`MultiSelect`](crate::prompt::MultiSelect).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Choice<T> {
    answer: T,
    label: String,
    hint: Option<String>,
    preselected: bool,
}

impl<T> Choice<T> {
    /// Build a choice carrying `answer` and displayed as `label`.
    #[must_use]
    pub fn new(answer: T, label: impl Into<String>) -> Self {
        Self {
            answer,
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

    /// Borrow the typed answer carried by this choice.
    #[must_use]
    pub const fn answer(&self) -> &T {
        &self.answer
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

    /// Consume this choice and return its typed answer.
    #[must_use]
    pub fn into_answer(self) -> T {
        self.answer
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
        if let Some(last) = self.choices.len().checked_sub(1) {
            self.cursor = index.min(last);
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
        let mut lines = ctx.header_active_lines(&self.prompt, None, RailTone::Active);

        let (start, end) = viewport_range(self.choices.len(), self.cursor, ctx.max_visible());
        let is_ascii = ctx.box_chars() == BoxChars::Ascii;
        if start > 0 {
            let arrow = if is_ascii { "^" } else { "↑" };
            let mut up = ctx.active_rail_prefix(RailTone::Active);
            up.push(Span::new(
                format!("{arrow} {start} more"),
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
            let avail_label = ctx.width().saturating_sub(row.width()).max(4);
            let label_text = clip_with_ellipsis(choice.label(), avail_label, ctx.box_chars());
            let label_span = Span::new(label_text, label_style);
            let pad = usize::from(label_column.saturating_sub(label_span.width()));
            row.push(label_span);
            if let Some(hint) = choice.hint_text() {
                push_aligned_hint(&mut row, pad, hint, ctx);
            }
            lines.push(row);
        }

        if end < self.choices.len() {
            let remaining = self.choices.len().saturating_sub(end);
            let arrow = if is_ascii { "v" } else { "↓" };
            let mut down = ctx.active_rail_prefix(RailTone::Active);
            down.push(Span::new(
                format!("{arrow} {remaining} more"),
                ctx.theme().muted_style(),
            ));
            lines.push(down);
        }

        if ctx.show_hints() {
            let sep = ctx.glyphs().separator_glyph();
            let default_hint = if is_ascii {
                format!("up/down move {sep} enter select")
            } else {
                format!("↑↓ move {sep} ⏎ select")
            };
            let hint_text = self.hint_override.as_deref().unwrap_or(&default_hint);
            lines.extend(ctx.footer_hint_lines(hint_text, RailTone::Active));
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
        let Some(len) = NonZeroUsize::new(self.choices.len()) else {
            return WidgetStep::Cancel;
        };
        let last = len.get().saturating_sub(1);
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "ctl_term::Key is non-exhaustive"
        )]
        match key {
            Key::Up | Key::Char('k') | Key::Ctrl('p') => {
                self.cursor = self.cursor.checked_sub(1).unwrap_or(last);
                WidgetStep::Continue
            }
            Key::Down | Key::Char('j') | Key::Ctrl('n') => {
                self.cursor = self.cursor.saturating_add(1) % len;
                WidgetStep::Continue
            }
            Key::Home => {
                self.cursor = 0;
                WidgetStep::Continue
            }
            Key::End => {
                self.cursor = last;
                WidgetStep::Continue
            }
            Key::PageUp => {
                self.cursor = self.cursor.saturating_sub(5);
                WidgetStep::Continue
            }
            Key::PageDown => {
                self.cursor = self.cursor.saturating_add(5).min(last);
                WidgetStep::Continue
            }
            Key::Enter => self
                .choices
                .get(self.cursor)
                .map_or(WidgetStep::Cancel, |choice| {
                    WidgetStep::Submit(choice.answer().clone())
                }),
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
    let start = cursor
        .saturating_sub(half)
        .min(total.saturating_sub(window));
    (start, start.saturating_add(window))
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

/// Append an aligned secondary choice hint, clipping cleanly with an ellipsis
/// on narrow terminals so choice rows stay on a single railed line.
pub(super) fn push_aligned_hint(row: &mut Line, pad: usize, hint: &str, ctx: &FrameContext<'_>) {
    const MIN_HINT_CELLS: u16 = 6;
    let sep = format!("  {} ", ctx.glyphs().separator_glyph());
    let sep_width = Span::new(&sep, Style::new()).width();
    let pad_width = u16::try_from(pad).unwrap_or(u16::MAX);
    let aligned_prefix = row
        .width()
        .saturating_add(pad_width)
        .saturating_add(sep_width);
    let (use_pad, remaining) = if ctx.width().saturating_sub(aligned_prefix) >= MIN_HINT_CELLS {
        (pad, ctx.width().saturating_sub(aligned_prefix))
    } else {
        let compact_prefix = row.width().saturating_add(sep_width);
        let compact_rem = ctx.width().saturating_sub(compact_prefix);
        if compact_rem < MIN_HINT_CELLS {
            return;
        }
        (0, compact_rem)
    };

    if use_pad > 0 {
        row.push(Span::new(" ".repeat(use_pad), Style::new()));
    }
    let clipped = clip_with_ellipsis(hint, remaining, ctx.box_chars());
    row.push(Span::new(
        format!("{sep}{clipped}"),
        ctx.theme().muted_style(),
    ));
}

pub(super) fn clip_with_ellipsis(text: &str, max_width: u16, box_chars: BoxChars) -> String {
    if Span::new(text, Style::new()).width() <= max_width {
        return text.to_owned();
    }
    let ellipsis = if box_chars == BoxChars::Ascii { "..." } else { "…" };
    let ellipsis_width = Span::new(ellipsis, Style::new()).width();
    let budget = max_width.saturating_sub(ellipsis_width);
    let mut out = String::new();
    let mut used = 0u16;
    let mut buf = [0u8; 4];
    for ch in text.chars() {
        let width = Span::new(ch.encode_utf8(&mut buf), Style::new()).width();
        if used.saturating_add(width) > budget {
            break;
        }
        out.push(ch);
        used = used.saturating_add(width);
    }
    let trimmed = out.trim_end();
    format!("{trimmed}{ellipsis}")
}
