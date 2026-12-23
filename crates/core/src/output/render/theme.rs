//! The styles a [`Document`](crate::Document) is drawn in.
//!
//! A document says what each span means through its [`Role`]. The theme says
//! what that meaning looks like. The renderer applies the theme when a
//! document becomes widgets, so the layout crates never see a role. The writer
//! decides afterwards whether to write the styles at all.

use ctl_text::Style;
use ctl_text::anstyle::{AnsiColor, Color};

use crate::document::{NoticeLevel, Role};

/// A bold span in one of the 16 named colours.
const fn bold(color: AnsiColor) -> Style {
    Style::new().bold().fg_color(Some(Color::Ansi(color)))
}

/// Maps each [`Role`], and the label of each [`NoticeLevel`], to a
/// [`Style`].
///
/// [`Theme::default`] is ctl-core's palette. It uses only the 16 named
/// colours and bold, so it looks the same at every colour depth:
///
/// | Role | Style |
/// |:--|:--|
/// | [`Role::Plain`] | none |
/// | [`Role::Heading`] | bold cyan |
/// | [`Role::Success`] | bold green |
/// | [`Role::Warning`] | bold yellow |
/// | [`Role::Error`] | bold red |
/// | [`Role::Metavar`] | bold yellow |
/// | [`Role::Muted`] | bright black |
/// | [`Role::Code`] | bold green |
/// | [`Role::Id`] | bold, in the terminal's own foreground |
/// | [`Role::Strong`] | bold |
/// | [`Role::Emphasis`] | italic |
///
/// A notice label takes the style of the role of the same name until
/// [`Theme::notice_style`] replaces it.
///
/// Equality compares the choices a theme holds, including which notice labels
/// were given their own style. It does not compare the output they draw. A
/// label set to its role's style draws the same as an unset one, yet the two
/// themes differ.
///
/// A theme replaces the default through [`RenderOptions::theme`],
/// [`View::theme`], and [`App::theme`]. It only says how a role looks:
/// whether colour is written is the colour mode's decision, so
/// [`ColorMode::Never`] writes none whatever the theme holds.
///
/// ```
/// use ctl_core::Theme;
/// use ctl_core::document::Role;
/// use ctl_core::text::anstyle::{AnsiColor, Style};
///
/// let magenta = Style::new().fg_color(Some(AnsiColor::Magenta.into()));
/// let theme = Theme::default().style(Role::Id, magenta);
/// assert_eq!(theme.role_style(Role::Id), magenta);
/// assert_eq!(
///     theme.role_style(Role::Heading),
///     Theme::default().role_style(Role::Heading)
/// );
/// ```
///
/// [`RenderOptions::theme`]: crate::RenderOptions::theme
/// [`ColorMode::Never`]: crate::ColorMode::Never
#[cfg_attr(
    feature = "view",
    doc = "",
    doc = "[`View::theme`]: crate::View::theme"
)]
#[cfg_attr(
    not(feature = "view"),
    doc = "",
    doc = "[`View::theme`]: crate#cargo-features"
)]
#[cfg_attr(feature = "app", doc = "", doc = "[`App::theme`]: crate::App::theme")]
#[cfg_attr(
    not(feature = "app"),
    doc = "",
    doc = "[`App::theme`]: crate#cargo-features"
)]
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Theme {
    plain: Style,
    heading: Style,
    success: Style,
    warning: Style,
    error: Style,
    metavar: Style,
    muted: Style,
    code: Style,
    id: Style,
    strong: Style,
    emphasis: Style,
    /// A notice label's own style, or `None` to take its role's.
    success_notice: Option<Style>,
    warning_notice: Option<Style>,
    error_notice: Option<Style>,
}

impl Theme {
    /// ctl-core's palette, the table in the [type docs](Self).
    ///
    /// The same as [`Theme::default`], usable in a `const`.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            plain: Style::new(),
            heading: bold(AnsiColor::Cyan),
            success: bold(AnsiColor::Green),
            warning: bold(AnsiColor::Yellow),
            error: bold(AnsiColor::Red),
            metavar: bold(AnsiColor::Yellow),
            muted: Style::new().fg_color(Some(Color::Ansi(AnsiColor::BrightBlack))),
            code: bold(AnsiColor::Green),
            id: Style::new().bold(),
            strong: Style::new().bold(),
            emphasis: Style::new().italic(),
            success_notice: None,
            warning_notice: None,
            error_notice: None,
        }
    }

    /// The style `role` is drawn in.
    #[must_use]
    pub const fn role_style(self, role: Role) -> Style {
        match role {
            Role::Plain | Role::LineBreak => self.plain,
            Role::Heading => self.heading,
            Role::Success => self.success,
            Role::Warning => self.warning,
            Role::Error => self.error,
            Role::Metavar => self.metavar,
            Role::Muted => self.muted,
            Role::Code => self.code,
            Role::Id => self.id,
            Role::Strong => self.strong,
            Role::Emphasis => self.emphasis,
        }
    }

    /// This theme with `role` drawn in `style`.
    #[must_use]
    pub const fn style(mut self, role: Role, style: Style) -> Self {
        match role {
            Role::Plain => self.plain = style,
            Role::Heading => self.heading = style,
            Role::Success => self.success = style,
            Role::Warning => self.warning = style,
            Role::Error => self.error = style,
            Role::Metavar => self.metavar = style,
            Role::Muted => self.muted = style,
            Role::Code => self.code = style,
            Role::Id => self.id = style,
            Role::Strong => self.strong = style,
            Role::Emphasis => self.emphasis = style,
            Role::LineBreak => {}
        }
        self
    }

    /// The style the label of a `level` notice (`success`, `warning`, or
    /// `error`) is drawn in: the style [`Theme::notice_style`] set, or
    /// else the style of the role of the same name.
    #[must_use]
    pub const fn label_style(self, level: NoticeLevel) -> Style {
        let (own, role) = match level {
            NoticeLevel::Success => (self.success_notice, self.success),
            NoticeLevel::Warning => (self.warning_notice, self.warning),
            NoticeLevel::Error => (self.error_notice, self.error),
        };
        match own {
            Some(style) => style,
            None => role,
        }
    }

    /// This theme with the label of a `level` notice drawn in `style`.
    #[must_use]
    pub const fn notice_style(mut self, level: NoticeLevel, style: Style) -> Self {
        match level {
            NoticeLevel::Success => self.success_notice = Some(style),
            NoticeLevel::Warning => self.warning_notice = Some(style),
            NoticeLevel::Error => self.error_notice = Some(style),
        }
        self
    }
}

impl Default for Theme {
    /// ctl-core's palette; see [`Theme::new`].
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests;
