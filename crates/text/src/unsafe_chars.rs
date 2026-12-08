//! Which characters are unsafe to print to a terminal as they are, and the
//! function that removes them.
//!
//! Text from outside the program can carry characters that act on the
//! terminal or on the layout instead of showing. A title, a commit subject,
//! or a file's contents can all hold them.
//!
//! A CLI that prints such text drops what [`is_unsafe`] refuses, with
//! [`strip_unsafe`].
//! [`Span::new`](crate::Span::new) and [`Text`](crate::Text) apply it too,
//! but keep a line break as a space or a newline. The words around it then
//! stay apart.
//!
//! The set is three whole sets, each taken by its definition:
//!
//! 1. General category Cc, the C0 controls, DEL, and the C1 controls, 65
//!    characters, through [`char::is_control`]. A control can start an escape
//!    sequence that moves the cursor, rewrites the screen, or sets the
//!    clipboard.
//! 2. The 12 directional formatting characters of UAX #9, from
//!    [`unicode_bidi::format_chars`]: ALM, LRM, RLM, LRE, RLE, PDF, LRO, RLO,
//!    LRI, RLI, FSI, and PDI. They reorder what the reader sees, so the text
//!    shown differs from the text held.
//! 3. General categories Zl and Zp, one character each: [`LINE_SEPARATOR`] and
//!    [`PARAGRAPH_SEPARATOR`]. A terminal or a tool may break a line there that
//!    the layout counted as one.
//!
//! The set follows Unicode 16.0.0 and UAX #9 revision 50, which unicode-bidi
//! 0.3.18 implements. Cc, Zl, and Zp have had the same members since
//! Unicode 1.1.
//!
//! The other format characters (general category Cf) stay. They neither act on
//! the terminal nor reorder text, and text needs them.
//!
//! - ZWJ joins emoji.
//! - ZWNJ shapes Persian and Indic scripts.
//! - The tag characters spell subdivision flags.
//! - The soft hyphen marks a break.
//! - The Arabic number signs render as visible marks.

use unicode_bidi::format_chars::{ALM, FSI, LRE, LRI, LRM, LRO, PDF, PDI, RLE, RLI, RLM, RLO};

/// U+2028 LINE SEPARATOR, the only character in general category Zl.
/// [`is_unsafe`] refuses it.
pub const LINE_SEPARATOR: char = '\u{2028}';

/// U+2029 PARAGRAPH SEPARATOR, the only character in general category Zp.
/// [`is_unsafe`] refuses it.
pub const PARAGRAPH_SEPARATOR: char = '\u{2029}';

/// Whether `character` is a Cc control, a directional formatting character,
/// or U+2028 or U+2029: the set the [module](self) defines.
///
/// Newline and tab are controls, so they are refused too. A caller that
/// keeps them checks for them first, or passes [`Keep`] to [`strip_unsafe`].
#[must_use]
pub fn is_unsafe(character: char) -> bool {
    character.is_control()
        || matches!(
            character,
            ALM | LRM
                | RLM
                | LRE
                | RLE
                | PDF
                | LRO
                | RLO
                | LRI
                | RLI
                | FSI
                | PDI
                | LINE_SEPARATOR
                | PARAGRAPH_SEPARATOR
        )
}

/// The controls [`strip_unsafe`] leaves in place.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum Keep {
    /// Nothing: every unsafe character goes, newline and tab included.
    Nothing,
    /// Newline and tab, the two controls that preformatted text needs.
    NewlineAndTab,
}

/// `text` without the characters [`is_unsafe`] refuses, except those `keep`
/// names.
///
/// A removed character leaves no space behind, so words on either side of a
/// removed line separator join. [`Text`](crate::Text) turns a line break into
/// a newline instead.
#[must_use]
pub fn strip_unsafe(text: &str, keep: Keep) -> String {
    text.chars()
        .filter(|character| match keep {
            Keep::Nothing => !is_unsafe(*character),
            Keep::NewlineAndTab => matches!(character, '\n' | '\t') || !is_unsafe(*character),
        })
        .collect()
}

#[cfg(test)]
mod tests;
