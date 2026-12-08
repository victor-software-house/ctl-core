//! Configuration options for [`PromptSession`](crate::prompt::PromptSession).

use ctl_text::BoxChars;

use super::glyphs::PromptGlyphs;
use super::theme::PromptTheme;
use crate::color::ColorMode;
use crate::render::RenderOptions;
use crate::theme::Theme;

/// Default maximum visible choice rows before scrolling a selection viewport.
pub const DEFAULT_MAX_VISIBLE: usize = 8;

/// Controls whether prompt widgets display bottom key-binding hint lines.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum HintVisibility {
    /// Display contextual key-binding hints under active prompts.
    #[default]
    Shown,
    /// Omit bottom key-binding hints for a compact prompt layout.
    Hidden,
}

/// Visual, width, theme, and glyph configuration for a prompt session.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PromptOptions {
    color: ColorMode,
    theme: Theme,
    prompt_theme: Option<PromptTheme>,
    glyphs: Option<PromptGlyphs>,
    box_chars: BoxChars,
    width: Option<u16>,
    height: Option<u16>,
    max_visible: usize,
    hints: HintVisibility,
    render_options: Option<RenderOptions>,
}

impl PromptOptions {
    /// Build default prompt options using [`ColorMode::Auto`], [`Theme::new`],
    /// Unicode rail glyphs, and up to [`DEFAULT_MAX_VISIBLE`] visible rows.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            color: ColorMode::Auto,
            theme: Theme::new(),
            prompt_theme: None,
            glyphs: None,
            box_chars: BoxChars::Unicode,
            width: None,
            height: None,
            max_visible: DEFAULT_MAX_VISIBLE,
            hints: HintVisibility::Shown,
            render_options: None,
        }
    }

    /// Set the colour policy for the prompt session.
    #[must_use]
    pub const fn color(mut self, color: ColorMode) -> Self {
        self.color = color;
        self
    }

    /// Set the semantic [`Theme`] used for embedded documents and derived
    /// prompt colours.
    #[must_use]
    pub const fn theme(mut self, theme: Theme) -> Self {
        self.theme = theme;
        self
    }

    /// Override the derived [`PromptTheme`] directly.
    #[must_use]
    pub const fn prompt_theme(mut self, prompt_theme: PromptTheme) -> Self {
        self.prompt_theme = Some(prompt_theme);
        self
    }

    /// Override the default [`PromptGlyphs`] set.
    #[must_use]
    pub fn glyphs(mut self, glyphs: PromptGlyphs) -> Self {
        self.glyphs = Some(glyphs);
        self
    }

    /// Set the box-drawing character set (`Unicode` or `Ascii`) for note boxes
    /// and default glyphs.
    #[must_use]
    pub const fn box_chars(mut self, box_chars: BoxChars) -> Self {
        self.box_chars = box_chars;
        self
    }

    /// Fix an explicit layout width in terminal cells, bypassing terminal width
    /// detection.
    #[must_use]
    pub const fn width(mut self, width: u16) -> Self {
        self.width = Some(width);
        self
    }

    /// Fix an explicit viewport height in terminal rows, bypassing terminal
    /// height detection when clamping scrollable choice viewports.
    #[must_use]
    pub const fn height(mut self, height: u16) -> Self {
        self.height = Some(height);
        self
    }

    /// Set the maximum number of visible rows in scrollable selection lists.
    /// Values below 1 are clamped to 1.
    #[must_use]
    pub const fn max_visible(mut self, max_visible: usize) -> Self {
        self.max_visible = if max_visible == 0 { 1 } else { max_visible };
        self
    }

    /// Control whether active prompts render bottom key-binding hints.
    #[must_use]
    pub const fn hints(mut self, hints: HintVisibility) -> Self {
        self.hints = hints;
        self
    }

    /// Supply explicit [`RenderOptions`] for documents embedded via
    /// [`PromptSession::document`](crate::prompt::PromptSession::document).
    #[must_use]
    #[expect(
        clippy::large_types_passed_by_value,
        reason = "matches RenderOptions' own by-value builder signature across ctl-core"
    )]
    pub const fn render_options(mut self, options: RenderOptions) -> Self {
        self.render_options = Some(options);
        self
    }

    /// Configured colour policy.
    #[must_use]
    pub const fn color_mode(&self) -> ColorMode {
        self.color
    }

    /// Configured explicit width, if any.
    #[must_use]
    pub const fn explicit_width(&self) -> Option<u16> {
        self.width
    }

    /// Configured explicit viewport height in rows, if any.
    #[must_use]
    pub const fn explicit_height(&self) -> Option<u16> {
        self.height
    }

    /// Configured box-drawing character set.
    #[must_use]
    pub const fn box_chars_mode(&self) -> BoxChars {
        self.box_chars
    }

    /// Configured maximum visible choice rows.
    #[must_use]
    pub const fn max_visible_rows(&self) -> usize {
        self.max_visible
    }

    /// Configured hint visibility.
    #[must_use]
    pub const fn hint_visibility(&self) -> HintVisibility {
        self.hints
    }

    /// Resolve the active [`PromptTheme`], falling back to deriving from
    /// [`Theme`].
    #[must_use]
    pub const fn resolved_prompt_theme(&self) -> PromptTheme {
        match self.prompt_theme {
            Some(theme) => theme,
            None => PromptTheme::from_theme(self.theme),
        }
    }

    /// Resolve the active [`PromptGlyphs`], falling back to matching
    /// [`Self::box_chars_mode`].
    #[must_use]
    pub fn resolved_glyphs(&self) -> PromptGlyphs {
        self.glyphs
            .clone()
            .unwrap_or_else(|| PromptGlyphs::for_box_chars(self.box_chars))
    }

    /// Resolve the [`RenderOptions`] used when laying out embedded documents.
    #[must_use]
    pub const fn resolved_render_options(&self) -> RenderOptions {
        match self.render_options {
            Some(options) => options,
            None => RenderOptions::new(self.color).theme(self.theme),
        }
    }
}

impl Default for PromptOptions {
    fn default() -> Self {
        Self::new()
    }
}
