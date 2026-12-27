//! Customisable glyph presets for interactive rail prompts.

use bok::{Defaults, Getters, With};
use ctl_text::BoxChars;

/// Symbol set drawn by interactive prompt rails, steps, and choices.
///
/// [`PromptGlyphs::unicode`] is the default preset: it pairs rounded rail
/// connectors with the pre-approved status symbols (`✔` done, `✘` cancelled,
/// `!` warning, `●`/`○` radio, `■`/`□` checkbox, `·` hint separator).
/// [`PromptGlyphs::cliclack`] and [`PromptGlyphs::ascii`] offer alternative
/// presets, and every individual glyph has a setter.
#[derive(Clone, Debug, Eq, Hash, PartialEq, With, Getters, Defaults)]
#[bok(
    with(no_prefix),
    getters(suffix = "_glyph"),
    defaults(
        file = "src/assets/prompt_glyphs.toml",
        section = "unicode",
        fn_name = "unicode",
        allow_unknown
    )
)]
pub struct PromptGlyphs {
    /// Top-left intro connector.
    intro: String,
    /// Vertical rail connector.
    rail: String,
    /// Bottom-left outro connector.
    rail_end: String,
    /// Active step marker.
    active: String,
    /// Completed step marker.
    done: String,
    /// Inline validation warning marker.
    warning: String,
    /// Cancelled or failed step marker.
    error: String,
    /// Note-card header marker.
    note: String,
    /// Selected radio marker.
    radio_on: String,
    /// Unselected radio marker.
    radio_off: String,
    /// Selected checkbox marker.
    check_on: String,
    /// Unselected checkbox marker.
    check_off: String,
    /// Focused-row pointer displayed beside multi-select checkboxes.
    pointer: String,
    /// Separator drawn between labels and hints.
    separator: String,
    /// Mask character for password input.
    #[bok(with(skip), getters(skip))]
    mask: char,
}

#[derive(Defaults)]
#[bok(
    file = "src/assets/prompt_glyphs.toml",
    section = "ascii",
    no_default_impl,
    fn_name = "load",
    allow_unknown
)]
struct AsciiGlyphs {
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

impl From<AsciiGlyphs> for PromptGlyphs {
    fn from(glyphs: AsciiGlyphs) -> Self {
        Self {
            intro: glyphs.intro,
            rail: glyphs.rail,
            rail_end: glyphs.rail_end,
            active: glyphs.active,
            done: glyphs.done,
            warning: glyphs.warning,
            error: glyphs.error,
            note: glyphs.note,
            radio_on: glyphs.radio_on,
            radio_off: glyphs.radio_off,
            check_on: glyphs.check_on,
            check_off: glyphs.check_off,
            pointer: glyphs.pointer,
            separator: glyphs.separator,
            mask: glyphs.mask,
        }
    }
}

impl PromptGlyphs {
    /// Classic diamond-rail preset inspired by `@clack/prompts` and `cliclack`.
    #[must_use]
    pub fn cliclack() -> Self {
        Self::unicode().done("◇").error("■")
    }

    /// Plain 7-bit ASCII preset for terminals without Unicode support.
    #[must_use]
    pub fn ascii() -> Self {
        Self::from(AsciiGlyphs::load())
    }

    /// Select the default glyph preset matching `box_chars`.
    #[must_use]
    pub fn for_box_chars(box_chars: BoxChars) -> Self {
        if box_chars == BoxChars::Ascii { Self::ascii() } else { Self::unicode() }
    }

    /// Replace the character used to mask secret input.
    #[must_use]
    pub const fn mask(mut self, ch: char) -> Self {
        self.mask = ch;
        self
    }

    /// Mask character for password input.
    #[must_use]
    pub const fn mask_char(&self) -> char {
        self.mask
    }
}
