//! Format choice, default-origin tracking, and JSON layout for [`super::View`].

use std::io::{self, IsTerminal};

use bok::EnumStr;

use crate::{
    format::{Format, FormatName},
    render::EnvChoice,
};

/// How JSON output is broken into lines. No layout adds ANSI.
///
/// The layout changes only whitespace, so every layout parses to the same
/// value.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, EnumStr)]
#[bok(copy, trim)]
#[non_exhaustive]
pub enum JsonLayout {
    /// One value per line, indented by two spaces.
    #[default]
    Pretty,
    /// The whole document on one line.
    Compact,
    /// [`Self::Pretty`] when stdout is a terminal, and [`Self::Compact`]
    /// otherwise.
    PrettyOnTerminal,
}

impl EnvChoice for JsonLayout {
    #[cfg(feature = "app")]
    const NAMES: &'static [&'static str] = Self::NAMES;

    fn parse(raw: &str) -> Option<Self> {
        Self::parse_str(raw)
    }
}

impl JsonLayout {
    /// [`Self::Pretty`] or [`Self::Compact`]: `PrettyOnTerminal` settled by
    /// whether stdout is a terminal, as it has always been, for a failure on
    /// stderr too.
    pub(crate) fn settled(self) -> Self {
        match self {
            Self::Pretty => Self::Pretty,
            Self::PrettyOnTerminal if io::stdout().is_terminal() => Self::Pretty,
            Self::Compact | Self::PrettyOnTerminal => Self::Compact,
        }
    }
}

/// Whether the settled format came from a named choice or from a registry
/// default, and whether stdout was a terminal when it defaulted.
#[derive(Copy, Clone, Eq, PartialEq)]
pub(super) enum FormatOrigin {
    Named,
    Defaulted { terminal: bool },
}

impl FormatOrigin {
    pub(super) const fn is_defaulted(self) -> bool {
        matches!(self, Self::Defaulted { terminal: _ })
    }

    pub(super) const fn is_piped_default(self) -> bool {
        matches!(self, Self::Defaulted { terminal: false })
    }
}

/// How a view knows its format. A named format was chosen by a flag, a
/// variable, a shorthand, or the caller. A defaulted one came from the
/// registry's default, and `--quiet` hides it even when it is a machine
/// format.
#[derive(Clone, Copy)]
pub(super) enum Choice {
    Named(&'static dyn Format),
    Defaulted {
        format: &'static dyn Format,
        terminal: bool,
    },
    Requested(FormatName),
    Unset,
}

impl Choice {
    /// The name this choice stands for, when it holds one.
    pub(super) fn name(self) -> Option<FormatName> {
        match self {
            Self::Named(format)
            | Self::Defaulted {
                format,
                terminal: _,
            } => Some(format.name()),
            Self::Requested(name) => Some(name),
            Self::Unset => None,
        }
    }

    /// The name of this kind of choice, for `Debug`.
    pub(super) const fn label(self) -> &'static str {
        match self {
            Self::Named(_) => "named",
            Self::Defaulted {
                format: _,
                terminal: _,
            } => "defaulted",
            Self::Requested(_) => "requested",
            Self::Unset => "unset",
        }
    }

    /// Which of the four this is, with a registered format compared by name.
    pub(super) fn key(self) -> (u8, Option<FormatName>, bool) {
        match self {
            Self::Named(_) => (0, self.name(), false),
            Self::Defaulted {
                format: _,
                terminal,
            } => (1, self.name(), terminal),
            Self::Requested(_) => (2, self.name(), false),
            Self::Unset => (3, None, false),
        }
    }
}
