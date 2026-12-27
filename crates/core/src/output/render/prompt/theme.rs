//! Customisable colour styles for interactive prompts derived from [`Theme`].

use bok::With;
use ctl_text::Style;
use ctl_text::anstyle::Effects;

use crate::document::Role;
use crate::theme::Theme;

/// Colour palette for interactive rail prompts, note boxes, and widgets.
///
/// [`PromptTheme::from_theme`] derives every slot from `ctl-core`'s semantic
/// [`Theme`], and each setter replaces one slot without changing the rest.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, With)]
#[bok(with(no_prefix), const)]
pub struct PromptTheme {
    /// Intro pill badge style.
    pill: Style,
    /// Active step marker and active rail style.
    accent: Style,
    /// Completed step and checked-item style.
    done: Style,
    /// Inline validation warning style.
    warning: Style,
    /// Cancelled or error state style.
    error: Style,
    /// Inactive vertical rail and note-card border style.
    rail: Style,
    /// Secondary hint, placeholder, and counter text style.
    muted: Style,
    /// Prompt question and note heading style.
    title: Style,
    /// Typed input and committed answer value style.
    answer: Style,
    /// Focused choice label style.
    focused: Style,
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
            answer: theme.role_style(Role::Plain),
            focused: accent,
        }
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
        self.answer
    }

    /// Focused choice label style.
    #[must_use]
    pub const fn focused_style(self) -> Style {
        self.focused
    }
}

impl Default for PromptTheme {
    fn default() -> Self {
        Self::new()
    }
}
