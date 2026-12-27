//! Customisable glyph presets for interactive rail prompts.

use bok::{Defaults, Getter, With};
use ctl_text::BoxChars;

/// Symbol set drawn by interactive prompt rails, steps, and choices.
///
/// [`PromptGlyphs::unicode`] is the default preset: it pairs rounded rail
/// connectors with the pre-approved status symbols (`✔` done, `✘` cancelled,
/// `!` warning, `●`/`○` radio, `■`/`□` checkbox, `·` hint separator).
/// [`PromptGlyphs::cliclack`] and [`PromptGlyphs::ascii`] offer alternative
/// presets, and every individual glyph has a setter.
#[derive(Clone, Debug, Eq, Hash, PartialEq, With, Getter, Defaults)]
#[bok(
    with(no_prefix),
    getter(suffix = "_glyph"),
    defaults(
        file = "src/assets/prompt_glyphs.toml",
        allow_unknown,
        preset(section = "unicode", default),
        preset(section = "ascii"),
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
    #[bok(with(const), getter(rename = "mask_char", no_suffix))]
    mask: char,
}

impl PromptGlyphs {
    /// Classic diamond-rail preset inspired by `@clack/prompts` and `cliclack`.
    #[must_use]
    pub fn cliclack() -> Self {
        Self::unicode().done("◇").error("■")
    }

    /// Select the default glyph preset matching `box_chars`.
    #[must_use]
    pub fn for_box_chars(box_chars: BoxChars) -> Self {
        if box_chars == BoxChars::Ascii { Self::ascii() } else { Self::unicode() }
    }
}
