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
