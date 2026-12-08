//! The shells a CLI writes scripts for, and the script a shell verb
//! prints.
//!
//! [`Shell`] needs the `shell` feature. [`Script`] and [`view`] also need
//! `view`. The `completion` and `shell-init` features build the verbs that
//! return a [`Script`].
#![cfg_attr(
    not(feature = "view"),
    doc = "",
    doc = "[`Script`]: crate#cargo-features",
    doc = "[`view`]: crate#cargo-features"
)]

mod detect;

use std::path::Path;

#[cfg(feature = "view")]
use serde::Serialize;

#[cfg(feature = "view")]
use crate::color::ColorMode;
#[cfg(feature = "view")]
use crate::document::Document;
#[cfg(feature = "view")]
use crate::format::FormatName;
#[cfg(feature = "view")]
use crate::view::{Present, View};

/// A shell a CLI prints a script for: bash, zsh, fish, PowerShell, and elvish.
///
/// Each verb declares the shells it takes. `completion` takes every variant.
/// `init` takes `InitShell`, the subset that has a hook, so a shell joins
/// `init` only when its hook has a tested form.
///
/// The set is closed, and the enum is deliberately not `#[non_exhaustive]`.
/// A caller matches on every variant, so the compiler shows each place a
/// new shell needs a script. Adding a shell is therefore a breaking release.
///
/// The command-line value is the lowercase name: `bash`, `zsh`, `fish`,
/// `powershell`, or `elvish`. PowerShell also answers to `pwsh`, the name
/// its cross-platform builds start as and the one mise passes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, clap::ValueEnum)]
#[cfg_attr(feature = "json", derive(serde::Serialize))]
#[cfg_attr(feature = "json", serde(rename_all = "lowercase"))]
#[expect(
    clippy::enum_variant_names,
    reason = "PowerShell is the shell's own name, and the command-line value is `powershell`"
)]
pub enum Shell {
    /// Bash.
    Bash,
    /// Zsh.
    Zsh,
    /// Fish.
    Fish,
    /// PowerShell, also written `pwsh`.
    #[value(name = "powershell", alias = "pwsh")]
    PowerShell,
    /// Elvish.
    Elvish,
}

impl Shell {
    /// The canonical lowercase CLI argument name for this shell.
    #[must_use]
    pub const fn cli_name(self) -> &'static str {
        match self {
            Self::Bash => "bash",
            Self::Zsh => "zsh",
            Self::Fish => "fish",
            Self::PowerShell => "powershell",
            Self::Elvish => "elvish",
        }
    }

    /// The conventional startup file where a user loads this shell's
    /// completion script.
    #[must_use]
    pub const fn startup_file(self) -> &'static str {
        match self {
            Self::Bash => "~/.bashrc",
            Self::Zsh => "~/.zshrc",
            Self::Fish => "~/.config/fish/config.fish",
            Self::PowerShell => "$PROFILE",
            Self::Elvish => "~/.config/elvish/rc.elv",
        }
    }

    /// The one-line command a user adds to [`Self::startup_file`] to load
    /// dynamic completions for `bin`.
    #[must_use]
    pub fn completion_line(self, bin: &str) -> String {
        match self {
            Self::Bash => format!("source <({bin} completion bash)"),
            Self::Zsh => format!("source <({bin} completion zsh)"),
            Self::Fish => format!("{bin} completion fish | source"),
            Self::PowerShell => {
                format!("{bin} completion powershell | Out-String | Invoke-Expression")
            }
            Self::Elvish => format!("eval ({bin} completion elvish | slurp)"),
        }
    }

    /// Identify a supported shell from an executable path or process name.
    ///
    /// Recognises Unix and Windows paths, login-shell `-name` prefixes, `.exe`
    /// suffixes, and versioned names such as `zsh-5.9`. Returns `None` for
    /// unsupported or empty paths.
    #[must_use]
    pub fn from_path(path: impl AsRef<Path>) -> Option<Self> {
        detect::from_path(path.as_ref())
    }

    /// Detect the user's login shell from the `SHELL` environment variable.
    #[must_use]
    pub fn resolved_login() -> Option<Self> {
        detect::resolved_login()
    }

    /// Detect the shell that spawned the current process from its parent
    /// process, or `None` when the parent is not a supported shell.
    #[must_use]
    pub fn resolved_running() -> Option<Self> {
        detect::resolved_running()
    }
}

/// One script for one shell, the result of a shell verb such as
/// `completion` or `init`.
///
/// Pretty and colourless output print the script as it is. JSON carries it
/// under `text`, beside the shell's name under `shell`.
#[cfg(feature = "view")]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Script {
    /// The shell that reads the script.
    pub shell: Shell,
    /// The script.
    pub text: String,
}

#[cfg(feature = "view")]
impl Present for Script {
    fn present(&self) -> Document {
        Document::new().verbatim(self.text.clone())
    }
}

/// The view a shell verb prints its [`Script`] through: the format requested
/// by `format`, no colour, and never quiet.
///
/// `json` prints the script in its envelope. Every other format, built-in or
/// registered, and no format at all, print the script text unchanged, so a
/// default that is a machine format cannot turn `eval "$(toy init zsh)"` into
/// a table. The script is the verb's whole result: `source <(toy completion
/// zsh)` would load nothing if `--quiet` or a quiet variable hid it. Route
/// the verb here from [`App::view`].
#[cfg_attr(
    feature = "app",
    doc = "",
    doc = "[`App::view`]: crate::app::App::view"
)]
#[cfg_attr(
    not(feature = "app"),
    doc = "",
    doc = "[`App::view`]: crate#cargo-features"
)]
#[cfg(feature = "view")]
#[must_use]
pub const fn view(format: Option<FormatName>) -> View {
    View::requested(format, ColorMode::Never).script()
}
