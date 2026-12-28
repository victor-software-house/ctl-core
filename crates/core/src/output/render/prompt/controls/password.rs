//! Masked [`Password`] input prompt that keeps secrets off screen.

use std::fmt;

use ctl_term::{CursorPosition, Key};
use ctl_text::{BoxChars, Line};

use super::input::{LineBuffer, Validator};
use crate::output::render::prompt::widget::{
    FrameContext, NavigationMode, RailTone, ValueTone, Widget, WidgetStep,
};

/// Interactive masked secret input prompt.
///
/// Active characters are rendered as the configured mask character (defaulting
/// to [`PromptGlyphs::mask_char`](crate::prompt::PromptGlyphs::mask_char)),
/// and the committed summary displays `(hidden)` so secrets never remain on
/// screen.
pub struct Password {
    prompt: String,
    buffer: LineBuffer,
    placeholder: Option<String>,
    mask_override: Option<char>,
    validator: Option<Validator>,
    warning: Option<String>,
    hint_override: Option<String>,
}

impl Password {
    /// Build a masked secret input prompt.
    #[must_use]
    pub fn new(prompt: impl Into<String>) -> Self {
        Self {
            prompt: prompt.into(),
            buffer: LineBuffer::default(),
            placeholder: None,
            mask_override: None,
            validator: None,
            warning: None,
            hint_override: None,
        }
    }

    /// Muted placeholder text displayed while the secret buffer is empty.
    #[must_use]
    pub fn placeholder(mut self, text: impl Into<String>) -> Self {
        self.placeholder = Some(text.into());
        self
    }

    /// Override the mask character drawn for each entered character.
    #[must_use]
    pub const fn mask(mut self, ch: char) -> Self {
        self.mask_override = Some(ch);
        self
    }

    /// Register a validator invoked on submit; an `Err(message)` renders an
    /// inline warning without revealing the secret.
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

impl fmt::Debug for Password {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Password")
            .field("prompt", &self.prompt)
            .field("placeholder", &self.placeholder)
            .field("mask_override", &self.mask_override)
            .field("warning", &self.warning)
            .finish_non_exhaustive()
    }
}

impl Widget for Password {
    type Output = String;

    fn render_active(&self, ctx: &FrameContext<'_>) -> Vec<Line> {
        let tone = if self.warning.is_some() { RailTone::Warning } else { RailTone::Active };
        let mut lines = ctx.header_active_lines(&self.prompt, None, tone);

        let mask = self
            .mask_override
            .unwrap_or_else(|| ctx.glyphs().mask_char());
        let mut field = ctx.active_rail_prefix(tone);
        self.buffer
            .push_rendered(&mut field, ctx, self.placeholder.as_deref(), Some(mask));
        lines.push(field);

        if let Some(warning) = &self.warning {
            lines.extend(ctx.warning_lines(warning));
        }

        if ctx.show_hints() {
            let default_hint =
                if ctx.box_chars() == BoxChars::Ascii { "enter confirm" } else { "⏎ confirm" };
            let hint_text = self.hint_override.as_deref().unwrap_or(default_hint);
            lines.extend(ctx.footer_hint_lines(hint_text, tone));
        } else {
            lines.push(ctx.active_rail_end(tone));
        }
        lines
    }

    fn cursor_position(&self, ctx: &FrameContext<'_>) -> Option<CursorPosition> {
        let tone = if self.warning.is_some() { RailTone::Warning } else { RailTone::Active };
        let field_line = ctx.header_active_lines(&self.prompt, None, tone).len();
        let mask = self
            .mask_override
            .unwrap_or_else(|| ctx.glyphs().mask_char());
        Some(self.buffer.cursor_position(ctx, field_line, Some(mask)))
    }

    fn render_submitted(&self, ctx: &FrameContext<'_>, _value: &Self::Output) -> Vec<Line> {
        ctx.committed_summary(&self.prompt, "(hidden)", ValueTone::Muted)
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
                let candidate = self.buffer.as_string();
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
