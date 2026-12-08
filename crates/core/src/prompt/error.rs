//! Errors returned by interactive prompt sessions and widgets.

use std::error::Error;
use std::fmt;
use std::io::{self, ErrorKind};

/// Failure returned when an interactive prompt cannot start, is cancelled, or
/// encounters an I/O error.
///
/// I/O failures retain their [`io::ErrorKind`] through [`Self::io_failure`] so
/// this error stays [`Clone`] and [`Eq`].
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum PromptError {
    /// The operator cancelled the prompt via `Esc`, `Ctrl+C`, or EOF.
    Cancelled,
    /// Standard input or standard error is not attached to an interactive
    /// terminal.
    NotInteractive,
    /// A selection widget was started with zero choices.
    EmptyChoices,
    /// Reading from input or writing to output failed with an I/O error kind.
    Io(ErrorKind),
}

impl PromptError {
    /// The [`io::ErrorKind`] when this failure came from terminal I/O.
    #[must_use]
    pub const fn io_failure(&self) -> Option<ErrorKind> {
        match self {
            Self::Io(kind) => Some(*kind),
            Self::Cancelled | Self::NotInteractive | Self::EmptyChoices => None,
        }
    }
}

impl From<io::Error> for PromptError {
    fn from(error: io::Error) -> Self {
        Self::Io(error.kind())
    }
}

impl fmt::Display for PromptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("prompt cancelled"),
            Self::NotInteractive => {
                f.write_str("interactive prompts require a terminal on stdin and stderr")
            }
            Self::EmptyChoices => f.write_str("selection prompt requires at least one choice"),
            Self::Io(kind) => write!(f, "prompt terminal I/O failed: {kind}"),
        }
    }
}

impl Error for PromptError {}
