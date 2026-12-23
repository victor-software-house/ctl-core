//! Multi-choice [`MultiSelect`] prompt with live selection counts, toggle-all,
//! and min/max validation bounds.

use std::num::NonZeroUsize;

use ctl_term::Key;
use ctl_text::{BoxChars, Line, Span, Style};

use super::super::error::PromptError;
use super::super::widget::{FrameContext, NavigationMode, RailTone, ValueTone, Widget, WidgetStep};
use super::select::{
    Choice, clip_with_ellipsis, hint_column_width, push_aligned_hint, viewport_range,
};

/// Interactive checkbox prompt returning zero or more selected choice values.
#[derive(Clone, Debug)]
pub struct MultiSelect<T> {
    prompt: String,
    choices: Vec<Choice<T>>,
    selected: Vec<bool>,
    cursor: usize,
    min_selected: usize,
    max_selected: Option<usize>,
    warning: Option<String>,
    hint_override: Option<String>,
}

impl<T> MultiSelect<T> {
    /// Build a multi-choice prompt initialised from each choice's
    /// [`Choice::is_preselected`] flag.
    #[must_use]
    pub fn new(prompt: impl Into<String>, choices: Vec<Choice<T>>) -> Self {
        let selected = choices.iter().map(Choice::is_preselected).collect();
        Self {
            prompt: prompt.into(),
            choices,
            selected,
            cursor: 0,
            min_selected: 0,
            max_selected: None,
            warning: None,
            hint_override: None,
        }
    }

    /// Require at least `min` selected items before submission succeeds.
    #[must_use]
    pub const fn min_selected(mut self, min: usize) -> Self {
        self.min_selected = min;
        self
    }

    /// Require at most `max` selected items before submission succeeds.
    #[must_use]
    pub const fn max_selected(mut self, max: usize) -> Self {
        self.max_selected = Some(max);
        self
    }

    /// Require at least one selected item (shorthand for `min_selected(1)`).
    #[must_use]
    pub const fn required(self) -> Self {
        self.min_selected(1)
    }

    /// Replace the default bottom key-binding hint text.
    #[must_use]
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint_override = Some(hint.into());
        self
    }

    fn selected_count(&self) -> usize {
        self.selected.iter().filter(|&&checked| checked).count()
    }

    fn selected_labels(&self) -> Vec<&str> {
        self.choices
            .iter()
            .zip(&self.selected)
            .filter_map(|(choice, &checked)| checked.then_some(choice.label()))
            .collect()
    }
}

impl<T: Clone> Widget for MultiSelect<T> {
    type Output = Vec<T>;

    fn check_ready(&self) -> Result<(), PromptError> {
        if self.choices.is_empty() {
            return Err(PromptError::EmptyChoices);
        }
        Ok(())
    }

    fn render_active(&self, ctx: &FrameContext<'_>) -> Vec<Line> {
        let tone = if self.warning.is_some() { RailTone::Warning } else { RailTone::Active };
        let count_badge = format!("{} selected", self.selected_count());
        let is_ascii = ctx.box_chars() == BoxChars::Ascii;
        let mut lines = ctx.header_active_lines(&self.prompt, Some(&count_badge), tone);

        let (start, end) = viewport_range(self.choices.len(), self.cursor, ctx.max_visible());
        if start > 0 {
            let arrow = if is_ascii { "^" } else { "↑" };
            let mut up = ctx.active_rail_prefix(tone);
            up.push(Span::new(
                format!("{arrow} {start} more"),
                ctx.theme().muted_style(),
            ));
            lines.push(up);
        }

        let label_column = hint_column_width(&self.choices);
        let pointer = ctx.glyphs().pointer_glyph();
        let pointer_pad =
            " ".repeat(usize::from(Span::new(pointer, Style::new()).width()).saturating_add(1));
        let pointer_style = match tone {
            RailTone::Active => ctx.theme().accent_style(),
            RailTone::Warning => ctx.theme().warning_style(),
        };
        for (index, choice) in self.choices.iter().enumerate().take(end).skip(start) {
            let focused = index == self.cursor;
            let checked = self.selected.get(index).copied().unwrap_or(false);
            let (glyph, glyph_style) = if checked {
                (ctx.glyphs().check_on_glyph(), ctx.theme().done_style())
            } else {
                (ctx.glyphs().check_off_glyph(), ctx.theme().rail_style())
            };
            let mut row = ctx.active_rail_prefix(tone);
            if focused {
                row.push(Span::new(pointer, pointer_style));
                row.push(Span::new(" ", Style::new()));
            } else {
                row.push(Span::new(&pointer_pad, Style::new()));
            }
            row.push(Span::new(glyph, glyph_style));
            row.push(Span::new(" ", Style::new()));
            let label_style = if focused {
                ctx.theme().focused_style()
            } else if checked {
                ctx.theme().value_style()
            } else {
                ctx.theme().muted_style()
            };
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
            let mut down = ctx.active_rail_prefix(tone);
            down.push(Span::new(
                format!("{arrow} {remaining} more"),
                ctx.theme().muted_style(),
            ));
            lines.push(down);
        }

        if let Some(warning) = &self.warning {
            lines.extend(ctx.warning_lines(warning));
        }

        if ctx.show_hints() {
            let sep = ctx.glyphs().separator_glyph();
            let default_hint = if is_ascii {
                format!("up/down move {sep} space toggle {sep} a all {sep} enter confirm")
            } else {
                format!("↑↓ move {sep} space toggle {sep} a all {sep} ⏎ confirm")
            };
            let hint_text = self.hint_override.as_deref().unwrap_or(&default_hint);
            lines.extend(ctx.footer_hint_lines(hint_text, tone));
        } else {
            lines.push(ctx.active_rail_end(tone));
        }
        lines
    }

    fn render_submitted(&self, ctx: &FrameContext<'_>, _value: &Self::Output) -> Vec<Line> {
        let labels = self.selected_labels();
        if labels.is_empty() {
            ctx.committed_summary(&self.prompt, "(none)", ValueTone::Muted)
        } else {
            ctx.committed_summary(&self.prompt, &labels.join(", "), ValueTone::Normal)
        }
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
            Key::Space => {
                if let Some(slot) = self.selected.get_mut(self.cursor) {
                    *slot = !*slot;
                }
                self.warning = None;
                WidgetStep::Continue
            }
            Key::Char('a') => {
                let all_checked = self.selected.iter().all(|&checked| checked);
                self.selected.fill(!all_checked);
                self.warning = None;
                WidgetStep::Continue
            }
            Key::Enter => {
                let count = self.selected_count();
                if count < self.min_selected {
                    let noun = if self.min_selected == 1 { "item" } else { "items" };
                    self.warning = Some(format!("select at least {} {noun}", self.min_selected));
                    return WidgetStep::Continue;
                }
                if let Some(max) = self.max_selected
                    && count > max
                {
                    let noun = if max == 1 { "item" } else { "items" };
                    self.warning = Some(format!("select at most {max} {noun}"));
                    return WidgetStep::Continue;
                }
                let picked = self
                    .choices
                    .iter()
                    .zip(&self.selected)
                    .filter(|&(_, &checked)| checked)
                    .map(|(choice, _)| choice.answer().clone())
                    .collect();
                WidgetStep::Submit(picked)
            }
            Key::BackTab if navigation == NavigationMode::AllowBack => WidgetStep::Back,
            Key::Escape | Key::Ctrl('c') | Key::Eof => WidgetStep::Cancel,
            _ => WidgetStep::Continue,
        }
    }
}
