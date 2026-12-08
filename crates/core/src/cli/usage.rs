//! Mise Usage spec from a clap [`Command`].
//!
//! A CLI answers `--usage-spec[=BIN]` before Clap parses, so it declares no
//! such flag. A mise file task that runs the CLI carries
//! [`mount_directives`], which end with [`mount_line`]: a `#USAGE mount`
//! line, from which mise asks the CLI for its spec. A user then runs
//! `mise run toy status` with no `--`. The `--` in the mount line is only how
//! mise fetches the spec, as mise documents.
//!
//! [`App::mounted_as`] answers the request for an [`App`], and [`take`] does
//! the same for a binary without one.
#![cfg_attr(
    feature = "app",
    doc = "",
    doc = "[`App::mounted_as`]: crate::App::mounted_as",
    doc = "[`App`]: crate::App"
)]
#![cfg_attr(
    not(feature = "app"),
    doc = "",
    doc = "[`App::mounted_as`]: crate#cargo-features",
    doc = "[`App`]: crate#cargo-features"
)]

mod args;
mod kdl;
mod nodes;
mod plain;

use std::env;
use std::io::{self, Write as _};
use std::process::ExitCode;

use clap::Command;

use crate::formatdoc;

/// Whether hidden subcommands appear in a rendered Usage spec.
///
/// The set is closed, and the enum is deliberately not `#[non_exhaustive]`:
/// a hidden subcommand is either written with `hide=#true` or left out.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum HiddenCommands {
    /// Emit hidden subcommands marked `hide=#true`, matching Clap's command
    /// tree.
    #[default]
    Include,
    /// Omit hidden subcommands and their descendants from the rendered spec.
    Omit,
}

/// Options controlling how a Clap [`Command`] is rendered as a Usage KDL spec.
///
/// Build one with [`Self::new`] and configure it with its setters. More
/// options can join it in a minor release.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub struct SpecOptions {
    hidden_commands: HiddenCommands,
}

impl SpecOptions {
    /// Build default options: hidden subcommands are included with
    /// `hide=#true`.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            hidden_commands: HiddenCommands::Include,
        }
    }

    /// Choose whether hidden subcommands appear in the rendered spec.
    #[must_use]
    pub const fn hidden_commands(mut self, policy: HiddenCommands) -> Self {
        self.hidden_commands = policy;
        self
    }

    /// The configured policy for hidden subcommands.
    #[must_use]
    pub const fn hidden_commands_policy(self) -> HiddenCommands {
        self.hidden_commands
    }

    pub(crate) fn keeps_subcommand(self, command: &Command) -> bool {
        match self.hidden_commands {
            HiddenCommands::Include => true,
            HiddenCommands::Omit => !command.is_hide_set(),
        }
    }
}

/// Render the Usage KDL spec of `command` as a mise task named `bin`.
///
/// Both the spec's `name` and `bin` are set to `bin`, so mise shows the task
/// name and not the real binary name. Every string reads back unchanged
/// under KDL v2: a character KDL v2 forbids literally is written escaped.
///
/// # Panics
///
/// Panics when an argument conflicts with an id that is neither an argument
/// nor a group of its command, as [`Command::get_arg_conflicts_with`] does.
#[must_use]
pub fn spec(command: Command, bin: &str) -> String {
    spec_with(command, bin, SpecOptions::new())
}

/// Render the Usage KDL spec of `command` as a mise task named `bin` under
/// `options`.
///
/// Use [`SpecOptions::hidden_commands`] with [`HiddenCommands::Omit`] to leave
/// hidden subcommands out of the rendered spec.
///
/// # Panics
///
/// Panics when an argument conflicts with an id that is neither an argument
/// nor a group of its command, as [`Command::get_arg_conflicts_with`] does.
#[must_use]
pub fn spec_with(mut command: Command, bin: &str, options: SpecOptions) -> String {
    command.set_bin_name(bin);
    nodes::document(command, bin, options).to_string()
}

/// The `#USAGE mount` line a mise file task carries for the task named
/// `task`.
///
/// The line runs `mise run --quiet <task> -- --usage-spec=<task>`. That
/// requests the task's own spec.
#[must_use]
pub fn mount_line(task: &str) -> String {
    formatdoc! {r#"#USAGE mount "mise run --quiet {task} -- --usage-spec={task}""#}
}

/// The mise directives a file task that runs a CLI carries for the task named
/// `task`, ending with [`mount_line`].
///
/// - `raw_args` passes argv through untouched.
/// - `raw` connects the CLI to the caller's stdin and stdout. Without it mise
///   relays each output line itself. Whenever mise's own colour is on, as under
///   `CLICOLOR_FORCE=1` even into a pipe, it appends an SGR reset to every
///   line. Then `--format json` piped to `jq` would carry an ESC byte the CLI
///   never wrote.
///
/// A raw task also gets no line prefix, and mise runs raw tasks one at a
/// time.
#[must_use]
pub fn mount_directives(task: &str) -> String {
    formatdoc! {"
        #MISE raw=true
        #MISE raw_args=true
        {mount}",
        mount = mount_line(task),
    }
}

/// If the process argv asks for `--usage-spec[=BIN]`, print the spec of `C` to
/// stdout and return the exit code to end with.
///
/// `default_bin` names the task when the flag has no `=BIN`. The result is
/// [`ExitCode::SUCCESS`] when the write worked and [`ExitCode::FAILURE`]
/// otherwise, and `None` when argv has no such flag.
#[must_use]
pub fn take<C: clap::CommandFactory>(default_bin: &str) -> Option<ExitCode> {
    take_with::<C>(default_bin, SpecOptions::new())
}

/// Like [`take`], rendering the Usage spec under `options`.
#[must_use]
pub fn take_with<C: clap::CommandFactory>(
    default_bin: &str,
    options: SpecOptions,
) -> Option<ExitCode> {
    let bin = spec_bin(env::args().skip(1), default_bin)?;
    let written = write!(
        io::stdout().lock(),
        "{}",
        spec_with(C::command(), &bin, options)
    );
    Some(if written.is_ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

/// Read `--usage-spec` or `--usage-spec=BIN` from `args`, which exclude the
/// program name.
///
/// Returns the task name the spec is for: `BIN`, or `default_bin` for a bare
/// flag or an empty `BIN`. Scanning stops at `--`, so an argument after it
/// never counts.
#[must_use]
pub fn spec_bin(
    args: impl IntoIterator<Item = impl AsRef<str>>,
    default_bin: &str,
) -> Option<String> {
    for arg in args {
        let arg = arg.as_ref();
        if arg == "--" {
            break;
        }
        if arg == "--usage-spec" {
            return Some(default_bin.to_owned());
        }
        if let Some(bin) = arg.strip_prefix("--usage-spec=") {
            return Some(if bin.is_empty() { default_bin.to_owned() } else { bin.to_owned() });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use clap::{CommandFactory, Parser};

    use super::{mount_directives, mount_line, spec, spec_bin};

    #[derive(Parser)]
    #[command(name = "toy")]
    struct Toy {
        #[command(subcommand)]
        command: ToyCommand,
    }

    #[derive(clap::Subcommand)]
    enum ToyCommand {
        Status,
        Check,
    }

    #[test]
    fn spec_bin_reads_equals_and_bare() {
        assert_eq!(spec_bin(["--usage-spec"], "qctl").as_deref(), Some("qctl"));
        assert_eq!(spec_bin(["--usage-spec=q"], "qctl").as_deref(), Some("q"));
        assert_eq!(spec_bin(["status"], "qctl"), None);
        assert_eq!(spec_bin(["status", "--", "--usage-spec"], "qctl"), None);
        assert_eq!(
            spec_bin(["--usage-spec=q", "--", "status"], "qctl").as_deref(),
            Some("q")
        );
    }

    #[test]
    fn spec_names_the_mounted_bin() {
        let text = spec(Toy::command(), "q");
        let missing: Vec<_> = ["name", "status"]
            .into_iter()
            .filter(|needle| !text.contains(needle))
            .collect();
        assert!(missing.is_empty(), "missing {missing:?} in {text}");
    }

    #[test]
    fn mount_line_is_the_mise_bootstrap() {
        assert_eq!(
            mount_line("q"),
            r#"#USAGE mount "mise run --quiet q -- --usage-spec=q""#
        );
    }

    #[test]
    fn mount_directives_end_with_the_mount_line() {
        let directives = mount_directives("q");
        assert_eq!(
            directives.lines().collect::<Vec<_>>(),
            [
                "#MISE raw=true",
                "#MISE raw_args=true",
                mount_line("q").as_str()
            ]
        );
    }
}
