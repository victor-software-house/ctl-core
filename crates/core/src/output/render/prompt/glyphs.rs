//! Customisable glyph presets for interactive rail prompts.

use ctl_text::BoxChars;

/// Symbol set drawn by interactive prompt rails, steps, and choices.
///
/// [`PromptGlyphs::unicode`] is the default preset: it pairs rounded rail
/// connectors with the pre-approved status symbols (`✔` done, `✘` cancelled,
/// `!` warning, `●`/`○` radio, `■`/`□` checkbox, `·` hint separator).
/// [`PromptGlyphs::cliclack`] and [`PromptGlyphs::ascii`] offer alternative
/// presets, and every individual glyph has a setter.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct PromptGlyphs {
    intro: String,
    rail: String,
    rail_end: String,
    active: String,
    done: String,
    warning: String,
    error: String,
    note: String,
    radio_on: String,
    radio_off: String,
    check_on: String,
    check_off: String,
    pointer: String,
    separator: String,
    mask: char,
}

impl PromptGlyphs {
    /// Refined Unicode rail preset using the workspace's pre-approved status
    /// symbols (`✔`, `✘`, `!`, `◆`, `◇`, `●`/`○`, `■`/`□`, `›`, `·`).
    #[must_use]
    pub fn unicode() -> Self {
        Self {
            intro: "┌".to_owned(),
            rail: "│".to_owned(),
            rail_end: "└".to_owned(),
            active: "◆".to_owned(),
            done: "✔".to_owned(),
            warning: "!".to_owned(),
            error: "✘".to_owned(),
            note: "◇".to_owned(),
            radio_on: "●".to_owned(),
            radio_off: "○".to_owned(),
            check_on: "■".to_owned(),
            check_off: "□".to_owned(),
            pointer: "›".to_owned(),
            separator: "·".to_owned(),
            mask: '•',
        }
    }

    /// Classic diamond-rail preset inspired by `@clack/prompts` and `cliclack`.
    #[must_use]
    pub fn cliclack() -> Self {
        Self {
            done: "◇".to_owned(),
            error: "■".to_owned(),
            ..Self::unicode()
        }
    }

    /// Plain 7-bit ASCII preset for terminals without Unicode support.
    #[must_use]
    pub fn ascii() -> Self {
        Self {
            intro: "+".to_owned(),
            rail: "|".to_owned(),
            rail_end: "+".to_owned(),
            active: ">".to_owned(),
            done: "v".to_owned(),
            warning: "!".to_owned(),
            error: "x".to_owned(),
            note: "+".to_owned(),
            radio_on: "(*)".to_owned(),
            radio_off: "( )".to_owned(),
            check_on: "[x]".to_owned(),
            check_off: "[ ]".to_owned(),
            pointer: ">".to_owned(),
            separator: "-".to_owned(),
            mask: '*',
        }
    }

    /// Select the default glyph preset matching `box_chars`.
    #[must_use]
    pub fn for_box_chars(box_chars: BoxChars) -> Self {
        if box_chars == BoxChars::Ascii { Self::ascii() } else { Self::unicode() }
    }

    /// Replace the top-left intro connector.
    #[must_use]
    pub fn intro(mut self, glyph: impl Into<String>) -> Self {
        self.intro = glyph.into();
        self
    }

    /// Replace the vertical rail connector.
    #[must_use]
    pub fn rail(mut self, glyph: impl Into<String>) -> Self {
        self.rail = glyph.into();
        self
    }

    /// Replace the bottom-left outro connector.
    #[must_use]
    pub fn rail_end(mut self, glyph: impl Into<String>) -> Self {
        self.rail_end = glyph.into();
        self
    }

    /// Replace the active step marker.
    #[must_use]
    pub fn active(mut self, glyph: impl Into<String>) -> Self {
        self.active = glyph.into();
        self
    }

    /// Replace the completed step marker.
    #[must_use]
    pub fn done(mut self, glyph: impl Into<String>) -> Self {
        self.done = glyph.into();
        self
    }

    /// Replace the inline validation warning marker.
    #[must_use]
    pub fn warning(mut self, glyph: impl Into<String>) -> Self {
        self.warning = glyph.into();
        self
    }

    /// Replace the cancelled or error step marker.
    #[must_use]
    pub fn error(mut self, glyph: impl Into<String>) -> Self {
        self.error = glyph.into();
        self
    }

    /// Replace the note-card header marker.
    #[must_use]
    pub fn note(mut self, glyph: impl Into<String>) -> Self {
        self.note = glyph.into();
        self
    }

    /// Replace the selected radio marker.
    #[must_use]
    pub fn radio_on(mut self, glyph: impl Into<String>) -> Self {
        self.radio_on = glyph.into();
        self
    }

    /// Replace the unselected radio marker.
    #[must_use]
    pub fn radio_off(mut self, glyph: impl Into<String>) -> Self {
        self.radio_off = glyph.into();
        self
    }

    /// Replace the selected checkbox marker.
    #[must_use]
    pub fn check_on(mut self, glyph: impl Into<String>) -> Self {
        self.check_on = glyph.into();
        self
    }

    /// Replace the unselected checkbox marker.
    #[must_use]
    pub fn check_off(mut self, glyph: impl Into<String>) -> Self {
        self.check_off = glyph.into();
        self
    }

    /// Replace the focused-row pointer shown beside multi-select checkboxes so
    /// focus remains visible even without colour.
    #[must_use]
    pub fn pointer(mut self, glyph: impl Into<String>) -> Self {
        self.pointer = glyph.into();
        self
    }

    /// Replace the separator drawn between labels and hints.
    #[must_use]
    pub fn separator(mut self, glyph: impl Into<String>) -> Self {
        self.separator = glyph.into();
        self
    }

    /// Replace the character used to mask secret input.
    #[must_use]
    pub const fn mask(mut self, ch: char) -> Self {
        self.mask = ch;
        self
    }

    /// Top-left intro connector.
    #[must_use]
    pub fn intro_glyph(&self) -> &str {
        &self.intro
    }

    /// Vertical rail connector.
    #[must_use]
    pub fn rail_glyph(&self) -> &str {
        &self.rail
    }

    /// Bottom-left outro connector.
    #[must_use]
    pub fn rail_end_glyph(&self) -> &str {
        &self.rail_end
    }

    /// Active step marker.
    #[must_use]
    pub fn active_glyph(&self) -> &str {
        &self.active
    }

    /// Completed step marker.
    #[must_use]
    pub fn done_glyph(&self) -> &str {
        &self.done
    }

    /// Inline validation warning marker.
    #[must_use]
    pub fn warning_glyph(&self) -> &str {
        &self.warning
    }

    /// Cancelled or failed step marker.
    #[must_use]
    pub fn error_glyph(&self) -> &str {
        &self.error
    }

    /// Note-card header marker.
    #[must_use]
    pub fn note_glyph(&self) -> &str {
        &self.note
    }

    /// Selected radio marker.
    #[must_use]
    pub fn radio_on_glyph(&self) -> &str {
        &self.radio_on
    }

    /// Unselected radio marker.
    #[must_use]
    pub fn radio_off_glyph(&self) -> &str {
        &self.radio_off
    }

    /// Selected checkbox marker.
    #[must_use]
    pub fn check_on_glyph(&self) -> &str {
        &self.check_on
    }

    /// Unselected checkbox marker.
    #[must_use]
    pub fn check_off_glyph(&self) -> &str {
        &self.check_off
    }

    /// Focused-row pointer displayed beside multi-select checkboxes.
    #[must_use]
    pub fn pointer_glyph(&self) -> &str {
        &self.pointer
    }

    /// Separator drawn between labels and hints.
    #[must_use]
    pub fn separator_glyph(&self) -> &str {
        &self.separator
    }

    /// Mask character for password input.
    #[must_use]
    pub const fn mask_char(&self) -> char {
        self.mask
    }
}

impl Default for PromptGlyphs {
    fn default() -> Self {
        Self::unicode()
    }
}
