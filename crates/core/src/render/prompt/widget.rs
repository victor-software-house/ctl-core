//! Open [`Widget`] trait and rail-line helpers shared by built-in and custom
//! interactive prompts.

use ctl_term::{CursorPosition, Key};
use ctl_text::{BoxChars, Line, Span, Style};

use super::error::PromptError;
use super::glyphs::PromptGlyphs;
use super::options::HintVisibility;
use super::theme::PromptTheme;

/// Whether a prompt step allows `Shift+Tab` navigation back to an earlier step.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum NavigationMode {
    /// Only advance or cancel (`Shift+Tab` is ignored).
    #[default]
    ForwardOnly,
    /// Allow `Shift+Tab` to return [`StepOutcome::Back`].
    AllowBack,
}

/// Visual tone for an active prompt rail and header marker.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum RailTone {
    /// Normal active prompt state (accent colour and active marker).
    #[default]
    Active,
    /// Inline validation error state (warning colour and warning marker).
    Warning,
}

/// Emphasis applied to a committed answer line.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum ValueTone {
    /// Standard committed answer text.
    #[default]
    Normal,
    /// Muted placeholder summary such as `(empty)`, `(none)`, or `(hidden)`.
    Muted,
}

/// Result of running one interactive step inside a session or form.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum StepOutcome<T> {
    /// The operator confirmed and submitted `T`.
    Submitted(T),
    /// The operator requested returning to the previous step (`Shift+Tab`).
    Back,
    /// The operator cancelled the prompt (`Esc`, `Ctrl+C`, or EOF).
    Cancelled,
}

/// Transition returned by [`Widget::handle_key`] for one key event.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum WidgetStep<T> {
    /// Keep the widget active and redraw its frame.
    Continue,
    /// Commit and return `T`.
    Submit(T),
    /// Return to the previous step in a multi-step form.
    Back,
    /// Cancel the widget cleanly.
    Cancel,
}

/// Visual context passed to [`Widget`] render methods for every frame.
///
/// Built-in and custom widgets use the helper methods here so active rails,
/// committed rows, validation warnings, and key hints stay visually uniform.
#[derive(Clone, Copy, Debug)]
pub struct FrameContext<'a> {
    theme: &'a PromptTheme,
    glyphs: &'a PromptGlyphs,
    width: u16,
    box_chars: BoxChars,
    max_visible: usize,
    hints: HintVisibility,
    navigation: NavigationMode,
    progress: Option<(usize, usize)>,
}

impl<'a> FrameContext<'a> {
    /// Construct a frame context for one render pass.
    #[must_use]
    #[expect(
        clippy::too_many_arguments,
        reason = "internal frame context assembled once per session redraw"
    )]
    pub(crate) const fn new(
        theme: &'a PromptTheme,
        glyphs: &'a PromptGlyphs,
        width: u16,
        box_chars: BoxChars,
        max_visible: usize,
        hints: HintVisibility,
        navigation: NavigationMode,
        progress: Option<(usize, usize)>,
    ) -> Self {
        Self {
            theme,
            glyphs,
            width,
            box_chars,
            max_visible,
            hints,
            navigation,
            progress,
        }
    }

    /// Active prompt palette.
    #[must_use]
    pub const fn theme(&self) -> &'a PromptTheme {
        self.theme
    }

    /// Active glyph set.
    #[must_use]
    pub const fn glyphs(&self) -> &'a PromptGlyphs {
        self.glyphs
    }

    /// Target width in terminal cells.
    #[must_use]
    pub const fn width(&self) -> u16 {
        self.width
    }

    /// Box-drawing character set (`Unicode` or `Ascii`).
    #[must_use]
    pub const fn box_chars(&self) -> BoxChars {
        self.box_chars
    }

    /// Maximum choice rows displayed before scrolling.
    #[must_use]
    pub const fn max_visible(&self) -> usize {
        self.max_visible
    }

    /// Whether contextual key hints should be rendered.
    #[must_use]
    pub fn show_hints(&self) -> bool {
        self.hints == HintVisibility::Shown
    }

    /// Whether `Shift+Tab` back navigation is enabled for this step.
    #[must_use]
    pub fn allow_back(&self) -> bool {
        self.navigation == NavigationMode::AllowBack
    }

    /// Optional `(current, total)` step counter when running inside a form.
    #[must_use]
    pub const fn progress(&self) -> Option<(usize, usize)> {
        self.progress
    }

    /// Build an active step header line: `◆  {prompt}` plus an optional badge
    /// and form step counter.
    #[must_use]
    pub fn header_active(&self, prompt: &str, badge: Option<&str>, tone: RailTone) -> Line {
        let mut line = Line::new();
        let (marker, marker_style) = match tone {
            RailTone::Active => (self.glyphs.active_glyph(), self.theme.accent_style()),
            RailTone::Warning => (self.glyphs.warning_glyph(), self.theme.warning_style()),
        };
        line.push(Span::new(marker, marker_style));
        line.push(Span::new("  ", Style::new()));
        line.push(Span::new(prompt, self.theme.title_style()));
        if let Some(extra) = badge {
            line.push(Span::new("  ", Style::new()));
            line.push(Span::new(extra, self.theme.muted_style()));
        }
        if let Some((step, total)) = self.progress {
            line.push(Span::new("  ", Style::new()));
            line.push(Span::new(
                format!("({step}/{total})"),
                self.theme.muted_style(),
            ));
        }
        line
    }

    /// Build a completed step header line: `✔  {prompt}`.
    #[must_use]
    pub fn header_done(&self, prompt: &str) -> Line {
        let mut line = Line::new();
        line.push(Span::new(self.glyphs.done_glyph(), self.theme.done_style()));
        line.push(Span::new("  ", Style::new()));
        line.push(Span::new(prompt, self.theme.title_style()));
        line
    }

    /// Build a cancelled step header line: `✘  {prompt}`.
    #[must_use]
    pub fn header_cancelled(&self, prompt: &str) -> Line {
        let mut line = Line::new();
        line.push(Span::new(
            self.glyphs.error_glyph(),
            self.theme.error_style(),
        ));
        line.push(Span::new("  ", Style::new()));
        line.push(Span::new(prompt, self.theme.muted_style()));
        line
    }

    /// Start a body line prefixed by the active rail (`│  `) coloured in
    /// accent or warning style.
    #[must_use]
    pub fn active_rail_prefix(&self, tone: RailTone) -> Line {
        let style = self.tone_style(tone);
        let mut line = Line::new();
        line.push(Span::new(self.glyphs.rail_glyph(), style));
        line.push(Span::new("  ", Style::new()));
        line
    }

    /// Start a committed or resting rail line (`│  `) coloured in rail style.
    #[must_use]
    pub fn rail_prefix(&self) -> Line {
        let mut line = Line::new();
        line.push(Span::new(self.glyphs.rail_glyph(), self.theme.rail_style()));
        line.push(Span::new("  ", Style::new()));
        line
    }

    /// A resting vertical rail spacer line (`│`).
    #[must_use]
    pub fn blank_rail(&self) -> Line {
        Line::from(Span::new(self.glyphs.rail_glyph(), self.theme.rail_style()))
    }

    /// An active vertical rail spacer line (`│`) coloured in accent or warning
    /// style.
    #[must_use]
    pub fn active_blank_rail(&self, tone: RailTone) -> Line {
        Line::from(Span::new(self.glyphs.rail_glyph(), self.tone_style(tone)))
    }

    /// Closing bottom corner (`└`) of an active prompt frame coloured in accent
    /// or warning style.
    #[must_use]
    pub fn active_rail_end(&self, tone: RailTone) -> Line {
        Line::from(Span::new(
            self.glyphs.rail_end_glyph(),
            self.tone_style(tone),
        ))
    }

    /// Build an inline validation warning row on the warning rail:
    /// `│  !  {message}`.
    #[must_use]
    pub fn warning_line(&self, message: &str) -> Line {
        let mut line = self.active_rail_prefix(RailTone::Warning);
        line.push(Span::new(
            self.glyphs.warning_glyph(),
            self.theme.warning_style(),
        ));
        line.push(Span::new("  ", Style::new()));
        line.push(Span::new(message, self.theme.warning_style()));
        line
    }

    /// Build a muted key-hint row on the active rail, appending the back-step
    /// hint automatically when [`Self::allow_back`] is true.
    #[must_use]
    pub fn hint_line(&self, text: &str, tone: RailTone) -> Line {
        let mut line = self.active_rail_prefix(tone);
        line.push(Span::new(text, self.theme.muted_style()));
        if self.allow_back() {
            line.push(Span::new(
                format!(" {} shift+tab back", self.glyphs.separator_glyph()),
                self.theme.muted_style(),
            ));
        }
        line
    }

    /// Build a closing footer row (`└  {text}`) carrying muted key hints on the
    /// active rail end cap, appending `shift+tab back` when
    /// [`Self::allow_back`] is true.
    #[must_use]
    pub fn footer_hint_line(&self, text: &str, tone: RailTone) -> Line {
        let mut line = Line::new();
        line.push(Span::new(
            self.glyphs.rail_end_glyph(),
            self.tone_style(tone),
        ));
        line.push(Span::new("  ", Style::new()));
        line.push(Span::new(text, self.theme.muted_style()));
        if self.allow_back() {
            line.push(Span::new(
                format!(" {} shift+tab back", self.glyphs.separator_glyph()),
                self.theme.muted_style(),
            ));
        }
        line
    }

    /// Build a compact two-line submitted block (`✔  {prompt}`, `│  {value}`,
    /// `│`).
    #[must_use]
    pub fn committed_summary(&self, prompt: &str, value: &str, tone: ValueTone) -> Vec<Line> {
        let style = match tone {
            ValueTone::Normal => self.theme.value_style(),
            ValueTone::Muted => self.theme.muted_style(),
        };
        let mut value_line = self.rail_prefix();
        value_line.push(Span::new(value, style));
        vec![self.header_done(prompt), value_line, self.blank_rail()]
    }

    /// Build a compact cancelled block (`✘  {prompt}`, `│  cancelled`, `│`).
    #[must_use]
    pub fn cancelled_summary(&self, prompt: &str) -> Vec<Line> {
        let mut note = self.rail_prefix();
        note.push(Span::new("cancelled", self.theme.muted_style()));
        vec![self.header_cancelled(prompt), note, self.blank_rail()]
    }

    const fn tone_style(&self, tone: RailTone) -> Style {
        match tone {
            RailTone::Active => self.theme.accent_style(),
            RailTone::Warning => self.theme.warning_style(),
        }
    }
}

/// Interactive prompt widget driven by
/// [`PromptSession`](crate::prompt::PromptSession).
///
/// Implement this trait to build domain-specific prompts that reuse
/// `ctl-core`'s rail styling, live redraws, raw keyboard decoding, and form
/// runner.
pub trait Widget {
    /// Typed value produced when the widget is submitted.
    type Output;

    /// Validate widget preconditions before entering raw mode or drawing.
    ///
    /// # Errors
    ///
    /// Returns a [`PromptError`] (such as [`PromptError::EmptyChoices`]) when
    /// the widget cannot run in its current configuration.
    fn check_ready(&self) -> Result<(), PromptError> {
        Ok(())
    }

    /// Render the active interactive frame.
    fn render_active(&self, ctx: &FrameContext<'_>) -> Vec<Line>;

    /// Optional native terminal cursor position inside the lines returned by
    /// [`Self::render_active`].
    ///
    /// Text-entry widgets return `Some(CursorPosition::new(line, column))` so
    /// [`LiveRegion`](ctl_term::LiveRegion) parks the terminal's own cursor at
    /// the insertion point; selection and confirmation widgets return `None` to
    /// keep the cursor hidden while active.
    fn cursor_position(&self, _ctx: &FrameContext<'_>) -> Option<CursorPosition> {
        None
    }

    /// Render the permanent committed summary after submission.
    fn render_submitted(&self, ctx: &FrameContext<'_>, value: &Self::Output) -> Vec<Line>;

    /// Render the permanent summary after cancellation.
    fn render_cancelled(&self, ctx: &FrameContext<'_>) -> Vec<Line>;

    /// Apply one decoded key event and return the next state transition.
    fn handle_key(&mut self, key: Key, navigation: NavigationMode) -> WidgetStep<Self::Output>;
}
