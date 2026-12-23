//! Single-line [`Input`] text prompt with UTF-8 cursor editing and live inline
//! validation.

use std::fmt;

use ctl_term::{CursorPosition, Key};
use ctl_text::{BoxChars, Line, Span, Style};

use super::super::widget::{FrameContext, NavigationMode, RailTone, ValueTone, Widget, WidgetStep};

/// Validation callback returning `Ok(())` when input is acceptable or an
/// actionable error message otherwise.
pub(super) type Validator = Box<dyn Fn(&str) -> Result<(), String>>;

/// Character-indexed line editing buffer shared by [`Input`] and
/// [`Password`](super::password::Password).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct LineBuffer {
    chars: Vec<char>,
    cursor: usize,
}

impl LineBuffer {
    pub(super) fn from_text(text: &str) -> Self {
        let chars: Vec<char> = text.chars().collect();
        let cursor = chars.len();
        Self { chars, cursor }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }

    pub(super) fn as_string(&self) -> String {
        self.chars.iter().collect()
    }

    pub(super) fn apply_edit_key(&mut self, key: Key) -> bool {
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "ctl_term::Key is non-exhaustive"
        )]
        match key {
            Key::Char(ch) => {
                self.chars.insert(self.cursor, ch);
                self.cursor = self.cursor.saturating_add(1);
                true
            }
            Key::Paste(text) => {
                let pasted: Vec<char> = text.chars().collect();
                if pasted.is_empty() {
                    return false;
                }
                let count = pasted.len();
                self.chars.splice(self.cursor..self.cursor, pasted);
                self.cursor = self.cursor.saturating_add(count);
                true
            }
            Key::Space => {
                self.chars.insert(self.cursor, ' ');
                self.cursor = self.cursor.saturating_add(1);
                true
            }
            Key::Backspace => {
                if let Some(prev) = self.cursor.checked_sub(1) {
                    self.cursor = prev;
                    self.chars.remove(self.cursor);
                    true
                } else {
                    false
                }
            }
            Key::Delete | Key::Ctrl('d') => {
                if self.cursor < self.chars.len() {
                    self.chars.remove(self.cursor);
                    true
                } else {
                    false
                }
            }
            Key::Left | Key::Ctrl('b') => {
                if let Some(prev) = self.cursor.checked_sub(1) {
                    self.cursor = prev;
                    true
                } else {
                    false
                }
            }
            Key::Right | Key::Ctrl('f') => {
                if self.cursor < self.chars.len() {
                    self.cursor = self.cursor.saturating_add(1);
                    true
                } else {
                    false
                }
            }
            Key::WordLeft | Key::Alt('b') => self.move_word_left(),
            Key::WordRight | Key::Alt('f') => self.move_word_right(),
            Key::Home | Key::Ctrl('a') => {
                if self.cursor > 0 {
                    self.cursor = 0;
                    true
                } else {
                    false
                }
            }
            Key::End | Key::Ctrl('e') => {
                if self.cursor < self.chars.len() {
                    self.cursor = self.chars.len();
                    true
                } else {
                    false
                }
            }
            Key::Ctrl('u') => {
                if self.cursor > 0 {
                    self.chars.drain(..self.cursor);
                    self.cursor = 0;
                    true
                } else {
                    false
                }
            }
            Key::Ctrl('k') => {
                if self.cursor < self.chars.len() {
                    self.chars.truncate(self.cursor);
                    true
                } else {
                    false
                }
            }
            Key::AltBackspace | Key::Ctrl('w') => self.delete_word_left(),
            Key::Alt('d') => self.delete_word_right(),
            _ => false,
        }
    }

    fn move_word_left(&mut self) -> bool {
        let before = self.cursor;
        while let Some(prev) = self.cursor.checked_sub(1)
            && self.chars.get(prev).is_some_and(|ch| ch.is_whitespace())
        {
            self.cursor = prev;
        }
        while let Some(prev) = self.cursor.checked_sub(1)
            && self.chars.get(prev).is_some_and(|ch| !ch.is_whitespace())
        {
            self.cursor = prev;
        }
        self.cursor != before
    }

    fn move_word_right(&mut self) -> bool {
        let before = self.cursor;
        while self
            .chars
            .get(self.cursor)
            .is_some_and(|ch| ch.is_whitespace())
        {
            self.cursor = self.cursor.saturating_add(1);
        }
        while self
            .chars
            .get(self.cursor)
            .is_some_and(|ch| !ch.is_whitespace())
        {
            self.cursor = self.cursor.saturating_add(1);
        }
        self.cursor != before
    }

    fn delete_word_left(&mut self) -> bool {
        let before = self.cursor;
        while let Some(prev) = self.cursor.checked_sub(1)
            && self.chars.get(prev).is_some_and(|ch| ch.is_whitespace())
        {
            self.cursor = prev;
            self.chars.remove(self.cursor);
        }
        while let Some(prev) = self.cursor.checked_sub(1)
            && self.chars.get(prev).is_some_and(|ch| !ch.is_whitespace())
        {
            self.cursor = prev;
            self.chars.remove(self.cursor);
        }
        self.cursor != before
    }

    fn delete_word_right(&mut self) -> bool {
        let before = self.chars.len();
        while self
            .chars
            .get(self.cursor)
            .is_some_and(|ch| ch.is_whitespace())
        {
            self.chars.remove(self.cursor);
        }
        while self
            .chars
            .get(self.cursor)
            .is_some_and(|ch| !ch.is_whitespace())
        {
            self.chars.remove(self.cursor);
        }
        self.chars.len() != before
    }

    pub(super) fn push_rendered(
        &self,
        line: &mut Line,
        ctx: &FrameContext<'_>,
        placeholder: Option<&str>,
        mask: Option<char>,
    ) {
        let prefix_width = line.width();
        let avail = ctx.width().saturating_sub(prefix_width).max(4);
        if self.chars.is_empty() {
            if let Some(text) = placeholder {
                let clipped = clip_to_width(text, avail);
                if !clipped.is_empty() {
                    line.push(Span::new(clipped, ctx.theme().muted_style()));
                }
            }
            return;
        }

        let window = self.visible_window(prefix_width, ctx.width(), mask);
        let (left_mark, right_mark) =
            if ctx.box_chars() == BoxChars::Ascii { ("<", ">") } else { ("‹", "›") };
        if window.start > 0 {
            line.push(Span::new(left_mark, ctx.theme().muted_style()));
        }
        let visible: String = self
            .chars
            .get(window.start..window.end)
            .unwrap_or_default()
            .iter()
            .map(|&ch| mask.unwrap_or(ch))
            .collect();
        if !visible.is_empty() {
            line.push(Span::new(visible, ctx.theme().value_style()));
        }
        if window.end < self.chars.len() {
            line.push(Span::new(right_mark, ctx.theme().muted_style()));
        }
    }

    pub(super) fn cursor_position(
        &self,
        ctx: &FrameContext<'_>,
        line_index: usize,
        mask: Option<char>,
    ) -> CursorPosition {
        let prefix_width = ctx.active_rail_prefix(RailTone::Active).width();
        let column = self
            .visible_window(prefix_width, ctx.width(), mask)
            .cursor_column;
        CursorPosition::new(line_index, column)
    }

    fn visible_window(
        &self,
        prefix_width: u16,
        frame_width: u16,
        mask: Option<char>,
    ) -> FieldWindow {
        if self.chars.is_empty() {
            return FieldWindow {
                start: 0,
                end: 0,
                cursor_column: prefix_width,
            };
        }

        let widths: Vec<u16> = self
            .chars
            .iter()
            .map(|&ch| char_display_width(mask.unwrap_or(ch)))
            .collect();
        let total: u16 = widths.iter().copied().fold(0u16, u16::saturating_add);
        let avail = frame_width.saturating_sub(prefix_width).max(4);

        if total < avail {
            let before = widths
                .iter()
                .take(self.cursor)
                .copied()
                .fold(0u16, u16::saturating_add);
            return FieldWindow {
                start: 0,
                end: self.chars.len(),
                cursor_column: prefix_width.saturating_add(before),
            };
        }

        let right_total: u16 = widths
            .iter()
            .skip(self.cursor)
            .copied()
            .fold(0u16, u16::saturating_add);
        let right_reserve = if self.cursor < widths.len() {
            let desired = (avail / 3).max(2);
            right_total.min(desired).saturating_add(1)
        } else {
            1
        };
        let left_budget = avail.saturating_sub(right_reserve.saturating_add(1));
        let mut start = self.cursor;
        let mut left_width = 0u16;
        while let Some(prev) = start.checked_sub(1) {
            let Some(&next_width) = widths.get(prev) else {
                break;
            };
            if left_width.saturating_add(next_width) > left_budget {
                break;
            }
            start = prev;
            left_width = left_width.saturating_add(next_width);
        }

        let left_indicator = u16::from(start > 0);
        let mut used = left_indicator.saturating_add(left_width);
        let max_line = if self.cursor == widths.len() { avail.saturating_sub(1) } else { avail };
        let mut end = self.cursor;
        while let Some(&next_width) = widths.get(end) {
            let right_indicator = u16::from(end.saturating_add(1) < widths.len());
            if used
                .saturating_add(next_width)
                .saturating_add(right_indicator)
                > max_line
            {
                break;
            }
            used = used.saturating_add(next_width);
            end = end.saturating_add(1);
        }

        FieldWindow {
            start,
            end,
            cursor_column: prefix_width
                .saturating_add(left_indicator)
                .saturating_add(left_width),
        }
    }
}

struct FieldWindow {
    start: usize,
    end: usize,
    cursor_column: u16,
}

fn char_display_width(ch: char) -> u16 {
    let mut buf = [0u8; 4];
    Span::new(ch.encode_utf8(&mut buf), Style::new()).width()
}

fn clip_to_width(text: &str, max_width: u16) -> String {
    let mut out = String::new();
    let mut used = 0u16;
    for ch in text.chars() {
        let width = char_display_width(ch);
        if used.saturating_add(width) > max_width {
            break;
        }
        out.push(ch);
        used = used.saturating_add(width);
    }
    out
}

/// Interactive single-line text input prompt with optional default,
/// placeholder, and inline validator.
pub struct Input {
    prompt: String,
    buffer: LineBuffer,
    default_text: Option<String>,
    placeholder: Option<String>,
    validator: Option<Validator>,
    warning: Option<String>,
    hint_override: Option<String>,
}

impl Input {
    /// Build a text input prompt.
    #[must_use]
    pub fn new(prompt: impl Into<String>) -> Self {
        Self {
            prompt: prompt.into(),
            buffer: LineBuffer::default(),
            default_text: None,
            placeholder: None,
            validator: None,
            warning: None,
            hint_override: None,
        }
    }

    /// Pre-fill the editable input buffer with `value`.
    #[must_use]
    pub fn initial(mut self, value: impl Into<String>) -> Self {
        let text = value.into();
        self.buffer = LineBuffer::from_text(&text);
        self
    }

    /// Fallback text submitted when the operator presses Enter on an empty
    /// buffer.
    #[must_use]
    pub fn default_text(mut self, value: impl Into<String>) -> Self {
        self.default_text = Some(value.into());
        self
    }

    /// Muted placeholder text displayed when the buffer is empty.
    #[must_use]
    pub fn placeholder(mut self, text: impl Into<String>) -> Self {
        self.placeholder = Some(text.into());
        self
    }

    /// Register a validator invoked on submit; an `Err(message)` renders an
    /// inline warning without closing the prompt.
    #[must_use]
    pub fn validator(mut self, f: impl Fn(&str) -> Result<(), String> + 'static) -> Self {
        self.validator = Some(Box::new(f));
        self
    }

    /// Replace the default bottom key-binding hint text.
    #[must_use]
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint_override = Some(hint.into());
        self
    }
}

impl fmt::Debug for Input {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Input")
            .field("prompt", &self.prompt)
            .field("default_text", &self.default_text)
            .field("placeholder", &self.placeholder)
            .field("warning", &self.warning)
            .finish_non_exhaustive()
    }
}

impl Widget for Input {
    type Output = String;

    fn render_active(&self, ctx: &FrameContext<'_>) -> Vec<Line> {
        let tone = if self.warning.is_some() { RailTone::Warning } else { RailTone::Active };
        let mut lines = ctx.header_active_lines(&self.prompt, None, tone);

        let mut field = ctx.active_rail_prefix(tone);
        let placeholder_text = self.placeholder.as_deref().or(self.default_text.as_deref());
        self.buffer
            .push_rendered(&mut field, ctx, placeholder_text, None);
        lines.push(field);

        if let Some(warning) = &self.warning {
            lines.extend(ctx.warning_lines(warning));
        }

        if ctx.show_hints() {
            let is_ascii = ctx.box_chars() == BoxChars::Ascii;
            let default_hint = match (
                self.buffer.is_empty(),
                self.default_text.as_deref(),
                self.placeholder.as_deref(),
            ) {
                (true, Some(_), None) if is_ascii => "enter use default".to_owned(),
                (true, Some(_), None) => "⏎ use default".to_owned(),
                (true, Some(default), Some(_)) if is_ascii => format!("enter default: {default}"),
                (true, Some(default), Some(_)) => format!("⏎ default: {default}"),
                (false, Some(_) | None, Some(_) | None) | (true, None, Some(_) | None)
                    if is_ascii =>
                {
                    "enter confirm".to_owned()
                }
                (false, Some(_) | None, Some(_) | None) | (true, None, Some(_) | None) => {
                    "⏎ confirm".to_owned()
                }
            };
            let hint_text = self.hint_override.as_deref().unwrap_or(&default_hint);
            lines.extend(ctx.footer_hint_lines(hint_text, tone));
        } else {
            lines.push(ctx.active_rail_end(tone));
        }
        lines
    }

    fn cursor_position(&self, ctx: &FrameContext<'_>) -> Option<CursorPosition> {
        let tone = if self.warning.is_some() { RailTone::Warning } else { RailTone::Active };
        let field_line = ctx.header_active_lines(&self.prompt, None, tone).len();
        Some(self.buffer.cursor_position(ctx, field_line, None))
    }

    fn render_submitted(&self, ctx: &FrameContext<'_>, value: &Self::Output) -> Vec<Line> {
        if value.is_empty() {
            ctx.committed_summary(&self.prompt, "(empty)", ValueTone::Muted)
        } else {
            ctx.committed_summary(&self.prompt, value, ValueTone::Normal)
        }
    }

    fn render_cancelled(&self, ctx: &FrameContext<'_>) -> Vec<Line> {
        ctx.cancelled_summary(&self.prompt)
    }

    fn handle_key(&mut self, key: Key, navigation: NavigationMode) -> WidgetStep<Self::Output> {
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "editing keys are delegated to LineBuffer::apply_edit_key"
        )]
        match key {
            Key::Enter => {
                let candidate = if self.buffer.is_empty() {
                    self.default_text.clone().unwrap_or_default()
                } else {
                    self.buffer.as_string()
                };
                if let Some(validator) = &self.validator
                    && let Err(message) = validator(&candidate)
                {
                    self.warning = Some(message);
                    return WidgetStep::Continue;
                }
                self.warning = None;
                WidgetStep::Submit(candidate)
            }
            Key::BackTab if navigation == NavigationMode::AllowBack => WidgetStep::Back,
            Key::Escape | Key::Ctrl('c') | Key::Eof => WidgetStep::Cancel,
            other => {
                if self.buffer.apply_edit_key(other) {
                    self.warning = None;
                }
                WidgetStep::Continue
            }
        }
    }
}
