//! Single-line [`Input`] text prompt with UTF-8 cursor editing and live inline
//! validation.

use std::{fmt, iter};

use ctl_term::Key;
use ctl_text::{Line, Span, Style};

use super::widget::{FrameContext, NavigationMode, RailTone, ValueTone, Widget, WidgetStep};

/// Validation callback returning `Ok(())` when input is acceptable or an
/// actionable error message otherwise.
pub(super) type Validator = Box<dyn Fn(&str) -> Result<(), String>>;

/// Character-indexed line editing buffer shared by [`Input`] and
/// [`Password`](super::Password).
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
                self.cursor += 1;
                true
            }
            Key::Space => {
                self.chars.insert(self.cursor, ' ');
                self.cursor += 1;
                true
            }
            Key::Backspace => {
                if self.cursor > 0 {
                    self.cursor -= 1;
                    self.chars.remove(self.cursor);
                    true
                } else {
                    false
                }
            }
            Key::Delete => {
                if self.cursor < self.chars.len() {
                    self.chars.remove(self.cursor);
                    true
                } else {
                    false
                }
            }
            Key::Left => {
                if self.cursor > 0 {
                    self.cursor -= 1;
                    true
                } else {
                    false
                }
            }
            Key::Right => {
                if self.cursor < self.chars.len() {
                    self.cursor += 1;
                    true
                } else {
                    false
                }
            }
            Key::Home | Key::Ctrl('a') => {
                self.cursor = 0;
                true
            }
            Key::End | Key::Ctrl('e') => {
                self.cursor = self.chars.len();
                true
            }
            Key::Ctrl('u') => {
                self.chars.clear();
                self.cursor = 0;
                true
            }
            Key::Ctrl('w') => {
                while self.cursor > 0 && self.chars[self.cursor - 1].is_whitespace() {
                    self.cursor -= 1;
                    self.chars.remove(self.cursor);
                }
                while self.cursor > 0 && !self.chars[self.cursor - 1].is_whitespace() {
                    self.cursor -= 1;
                    self.chars.remove(self.cursor);
                }
                true
            }
            _ => false,
        }
    }

    pub(super) fn push_rendered(
        &self,
        line: &mut Line,
        value_style: Style,
        cursor_style: Style,
        placeholder: Option<(&str, Style)>,
        mask: Option<char>,
    ) {
        if self.chars.is_empty() {
            if let Some((text, placeholder_style)) = placeholder {
                let mut iter = text.chars();
                if let Some(first) = iter.next() {
                    line.push(Span::new(first.to_string(), cursor_style));
                    let rest: String = iter.collect();
                    if !rest.is_empty() {
                        line.push(Span::new(rest, placeholder_style));
                    }
                    return;
                }
            }
            line.push(Span::new(" ", cursor_style));
            return;
        }

        let display = |slice: &[char]| -> String {
            mask.map_or_else(
                || slice.iter().collect(),
                |ch| iter::repeat_n(ch, slice.len()).collect(),
            )
        };

        let before = display(&self.chars[..self.cursor]);
        if !before.is_empty() {
            line.push(Span::new(before, value_style));
        }
        if self.cursor < self.chars.len() {
            let at = display(&self.chars[self.cursor..=self.cursor]);
            line.push(Span::new(at, cursor_style));
            let after = display(&self.chars[self.cursor + 1..]);
            if !after.is_empty() {
                line.push(Span::new(after, value_style));
            }
        } else {
            line.push(Span::new(" ", cursor_style));
        }
    }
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
        let mut lines = Vec::new();
        lines.push(ctx.header_active(&self.prompt, None, tone));

        let mut field = ctx.active_rail_prefix(tone);
        let placeholder_text = self.placeholder.as_deref().or(self.default_text.as_deref());
        self.buffer.push_rendered(
            &mut field,
            ctx.theme().value_style(),
            ctx.theme().cursor_style(),
            placeholder_text.map(|text| (text, ctx.theme().muted_style())),
            None,
        );
        lines.push(field);

        if let Some(warning) = &self.warning {
            lines.push(ctx.warning_line(warning));
        }

        if ctx.show_hints() {
            let hint_text = self.hint_override.as_deref().unwrap_or("⏎ confirm");
            lines.push(ctx.hint_line(hint_text, tone));
        }
        lines.push(ctx.active_blank_rail(tone));
        lines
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
