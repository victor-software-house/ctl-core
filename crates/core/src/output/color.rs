//! The colour policy for pretty output: `auto`, `always`, or `never`.
//!
//! [`ColorMode`] parses from those three lowercase names, and `Display` prints
//! them back. With the `cli` feature it is a Clap value enum, so
//! `OutputArgs` parses `--color` into it. JSON
//! output ignores it and never contains ANSI.
//!
//! ```
//! use ctl_core::color::ColorMode;
//!
//! assert_eq!("always".parse::<ColorMode>(), Ok(ColorMode::Always));
//! assert_eq!(ColorMode::default(), ColorMode::Auto);
//! assert!("rainbow".parse::<ColorMode>().is_err());
//! ```

/// Hosts `JsonSchema`.
mod wire {
    use bok::EnumStr;

    /// The colour policy for styled output. JSON output never holds an escape
    /// sequence.
    ///
    /// It converts into [`ctl_term::ColorMode`] with `From`, for a CLI that
    /// writes a widget through a [`Console`].
    ///
    /// The set is closed, and the enum is not `#[non_exhaustive]`: colour is
    /// on, off, or decided by the stream and the environment.
    #[cfg_attr(
        any(feature = "view", feature = "help", feature = "live"),
        doc = "",
        doc = "[`ctl_term::ColorMode`]: crate::term::ColorMode",
        doc = "[`Console`]: crate::term::Console"
    )]
    #[cfg_attr(
        not(any(feature = "view", feature = "help", feature = "live")),
        doc = "",
        doc = "[`ctl_term::ColorMode`]: crate#cargo-features",
        doc = "[`Console`]: crate#cargo-features"
    )]
    #[derive(Clone, Copy, Debug, Default, Eq, PartialEq, EnumStr)]
    #[bok(rename_all = "lowercase")]
    #[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
    #[cfg_attr(feature = "json", bok(serde))]
    #[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
    #[cfg_attr(feature = "schema", serde(rename_all = "lowercase"))]
    pub enum ColorMode {
        #[default]
        /// Colour when the stream is a terminal and the environment allows it.
        ///
        /// The first rule that applies wins. A non-empty `NO_COLOR` turns
        /// colour off. A non-empty `CLICOLOR_FORCE` other than `0`, or a
        /// non-empty `FORCE_COLOR` other than `0` or `false`, turns it on.
        /// `CLICOLOR=0` or `TERM=dumb` turns it off. Otherwise the stream
        /// decides: colour when it is a terminal.
        Auto,
        /// Colour, whatever the environment holds.
        Always,
        /// No colour, whatever the environment holds.
        Never,
    }
}

pub use wire::ColorMode;

/// The same policy in ctl-term's terms, so a CLI that writes a widget through
/// [`Console`](crate::term::Console) passes the colour mode its flags parsed.
#[cfg(any(feature = "view", feature = "help", feature = "live"))]
impl From<ColorMode> for ctl_term::ColorMode {
    fn from(mode: ColorMode) -> Self {
        match mode {
            ColorMode::Auto => Self::Auto,
            ColorMode::Always => Self::Always,
            ColorMode::Never => Self::Never,
        }
    }
}

#[cfg(test)]
mod tests {
    use indoc::indoc;

    use super::ColorMode;

    #[test]
    fn parse_rejects_junk() {
        let doc = indoc! {"
            auto
            always
            never
        "};
        for line in doc.lines() {
            assert!(line.parse::<ColorMode>().is_ok(), "{line}");
        }
        let error = "rainbow".parse::<ColorMode>().unwrap_err();
        assert_eq!(error.input(), Some("rainbow"));
        assert_eq!(error.expected(), ColorMode::NAMES);
    }
}
