//! Customisable colour styles for interactive prompts derived from [`Theme`].

use ctl_text::Style;
use ctl_text::anstyle::Effects;

use crate::document::Role;
use crate::theme::Theme;

/// Colour palette for interactive rail prompts, note boxes, and widgets.
///
/// [`PromptTheme::from_theme`] derives every slot from `ctl-core`'s semantic
/// [`Theme`], and each setter replaces one slot without changing the rest.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct PromptTheme {
    pill: Style,
    accent: Style,
    done: Style,
    warning: Style,
    error: Style,
    rail: Style,
    muted: Style,
    title: Style,
    value: Style,
    focused: Style,
    cursor: Style,
}

impl PromptTheme {
    /// Default prompt palette derived from [`Theme::new`].
    #[must_use]
    pub const fn new() -> Self {
        Self::from_theme(Theme::new())
    }

    /// Derive a prompt palette from `theme`.
    #[must_use]
    pub const fn from_theme(theme: Theme) -> Self {
        let accent = theme.role_style(Role::Heading);
        let pill = Style::new()
            .fg_color(accent.get_fg_color())
            .bg_color(accent.get_bg_color())
            .effects(accent.get_effects().insert(Effects::INVERT));
        Self {
            pill,
            accent,
            done: theme.role_style(Role::Success),
            warning: theme.role_style(Role::Warning),
            error: theme.role_style(Role::Error),
            rail: theme.role_style(Role::Muted),
            muted: theme.role_style(Role::Muted),
            title: theme.role_style(Role::Id),
            value: theme.role_style(Role::Plain),
            focused: theme.role_style(Role::Id),
            cursor: Style::new().effects(Effects::INVERT),
        }
    }

    /// Replace the intro pill badge style.
    #[must_use]
    pub const fn pill(mut self, style: Style) -> Self {
        self.pill = style;
        self
    }

    /// Replace the active step marker and active rail style.
    #[must_use]
    pub const fn accent(mut self, style: Style) -> Self {
        self.accent = style;
        self
    }

    /// Replace the completed step and checked-item style.
    #[must_use]
    pub const fn done(mut self, style: Style) -> Self {
        self.done = style;
        self
    }

    /// Replace the inline validation warning style.
    #[must_use]
    pub const fn warning(mut self, style: Style) -> Self {
        self.warning = style;
        self
    }

    /// Replace the cancelled or error state style.
    #[must_use]
    pub const fn error(mut self, style: Style) -> Self {
        self.error = style;
        self
    }

    /// Replace the inactive vertical rail and note-card border style.
    #[must_use]
    pub const fn rail(mut self, style: Style) -> Self {
        self.rail = style;
        self
    }

    /// Replace secondary hint, placeholder, and counter text style.
    #[must_use]
    pub const fn muted(mut self, style: Style) -> Self {
        self.muted = style;
        self
    }

    /// Replace the prompt question and note heading style.
    #[must_use]
    pub const fn title(mut self, style: Style) -> Self {
        self.title = style;
        self
    }

    /// Replace typed input and committed answer value style.
    #[must_use]
    pub const fn value(mut self, style: Style) -> Self {
        self.value = style;
        self
    }

    /// Replace the focused choice label style.
    #[must_use]
    pub const fn focused(mut self, style: Style) -> Self {
        self.focused = style;
        self
    }

    /// Replace the text cursor highlight style.
    #[must_use]
    pub const fn cursor(mut self, style: Style) -> Self {
        self.cursor = style;
        self
    }

    /// Intro badge style.
    #[must_use]
    pub const fn pill_style(self) -> Style {
        self.pill
    }

    /// Active marker and active rail style.
    #[must_use]
    pub const fn accent_style(self) -> Style {
        self.accent
    }

    /// Completed step and checked-item style.
    #[must_use]
    pub const fn done_style(self) -> Style {
        self.done
    }

    /// Inline validation warning style.
    #[must_use]
    pub const fn warning_style(self) -> Style {
        self.warning
    }

    /// Cancelled or failed step style.
    #[must_use]
    pub const fn error_style(self) -> Style {
        self.error
    }

    /// Inactive rail and border style.
    #[must_use]
    pub const fn rail_style(self) -> Style {
        self.rail
    }

    /// Secondary hint and muted text style.
    #[must_use]
    pub const fn muted_style(self) -> Style {
        self.muted
    }

    /// Prompt question and note heading style.
    #[must_use]
    pub const fn title_style(self) -> Style {
        self.title
    }

    /// Entered and committed value style.
    #[must_use]
    pub const fn value_style(self) -> Style {
        self.value
    }

    /// Focused choice label style.
    #[must_use]
    pub const fn focused_style(self) -> Style {
        self.focused
    }

    /// Text input cursor highlight style.
    #[must_use]
    pub const fn cursor_style(self) -> Style {
        self.cursor
    }
}

impl Default for PromptTheme {
    fn default() -> Self {
        Self::new()
    }
}
