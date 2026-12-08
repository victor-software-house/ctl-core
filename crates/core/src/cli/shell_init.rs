//! Shell integration: one `init <SHELL>` verb that hooks a CLI into the
//! user's shell.
//!
//! The verb prints a script that runs one command of the CLI in the
//! foreground, before the shell draws its first prompt. It never runs again in
//! that shell. The CLI declares the command once as a [`Hook`], and ctl-core
//! writes every line of shell syntax from it.
//!
//! The hook runs only when every declared environment guard passes and the
//! binary is on `PATH`. A startup file that loads the script therefore stays
//! safe on a machine without the CLI, or outside the context the guards mark.
//! Loading the script twice installs the hook once.
//!
//! A CLI flattens [`InitCommand`] into its subcommands, routes the verb to
//! [`shell::view`], and returns the script. The example needs `clap` with its
//! `derive` feature, as the [crate quick start](crate#quick-start) shows:
//!
//! ```no_run
//! use ctl_core::prelude::*;
//! use ctl_core::shell;
//! use ctl_core::shell_init::{Hook, InitCommand};
//!
//! #[derive(Parser)]
//! struct Cli {
//!     #[command(flatten)]
//!     output: OutputArgs,
//!     #[command(subcommand)]
//!     command: Command,
//! }
//!
//! #[derive(Subcommand)]
//! enum Command {
//!     #[command(flatten)]
//!     Init(InitCommand),
//! }
//!
//! fn main() -> ExitCode {
//!     App::<Cli>::new("toy")
//!         .view(|cli| match cli.command {
//!             Command::Init(_) => shell::view(cli.output.format),
//!         })
//!         .run(|cli| match cli.command {
//!             Command::Init(command) => {
//!                 let hook = Hook::new("toy", "pick", "TOY_BLOCK")?;
//!                 Ok(command.script(&hook))
//!             }
//!         })
//! }
//! ```
//!
//! A user loads the script from a startup file. Each script names its
//! line in its first comment:
//!
//! | Shell | Startup file | Line |
//! |:--|:--|:--|
//! | bash | `~/.bashrc` | `eval "$(toy init bash)"` |
//! | zsh | `~/.zshrc` | `eval "$(toy init zsh)"` |
//! | fish | `~/.config/fish/config.fish` | `toy init fish \| source` |
//!
//! The script calls the binary by name and carries no path or setting read
//! at `init` time, so a saved copy keeps working across upgrades.
//!
//! [`shell::view`]: crate::shell::view

use std::error::Error;
use std::fmt;

use crate::formatdoc;
use crate::shell::{Script, Shell};

#[derive(Debug, Clone, PartialEq, Eq)]
enum EnvGuard {
    Set(String),
    Equals { variable: String, expected: String },
    Unset(String),
}

/// A command of the CLI that the shell runs once, in the foreground, before
/// its first prompt.
///
/// It runs as `command <bin> <args...>`, and only when every declared
/// environment guard passes and `bin` is on `PATH`. Each shell removes the
/// hook before running the command, so a later prompt never runs it again.
///
/// In bash, another tool, such as bash-preexec, can rewrite `PROMPT_COMMAND`
/// so that the removal misses. So bash's hook also sets a variable it checks
/// first.
///
/// Every part is one plain word the shell reads without quoting, validated on
/// construction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hook {
    bin: String,
    args: Vec<String>,
    guards: Vec<EnvGuard>,
}

impl Hook {
    /// Declare the hook that runs `bin subcommand` when `variable` is set.
    ///
    /// # Errors
    ///
    /// Returns a [`HookError`] naming the first part that is not a plain word.
    ///
    /// - `bin` and `subcommand` take letters, digits, `-`, and `_`, and start
    ///   with a letter or digit.
    /// - `variable` takes letters, digits, and `_`, and does not start with a
    ///   digit.
    pub fn new(bin: &str, subcommand: &str, variable: &str) -> Result<Self, HookError> {
        if !is_command_word(bin) {
            return Err(HookError::Bin(bin.to_owned()));
        }
        if !is_command_word(subcommand) {
            return Err(HookError::Subcommand(subcommand.to_owned()));
        }
        if !is_variable_name(variable) {
            return Err(HookError::Variable(variable.to_owned()));
        }
        Ok(Self {
            bin: bin.to_owned(),
            args: vec![subcommand.to_owned()],
            guards: vec![EnvGuard::Set(variable.to_owned())],
        })
    }

    /// Declare a hook for `bin` with plain command-line arguments (including
    /// flags such as `--startup`) and no initial environment guards.
    ///
    /// Chain [`Hook::require_set`], [`Hook::require_equals`], and
    /// [`Hook::require_unset`] to guard when the hook runs.
    ///
    /// # Errors
    ///
    /// Returns [`HookError::Bin`] if `bin` is not a plain command word.
    /// Returns [`HookError::Arg`] if any argument is not a plain word of
    /// letters, digits, `-`, and `_` containing at least one letter or digit.
    pub fn command<I, S>(bin: &str, args: I) -> Result<Self, HookError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        if !is_command_word(bin) {
            return Err(HookError::Bin(bin.to_owned()));
        }
        let mut checked = Vec::new();
        for arg in args {
            let text = arg.as_ref();
            if !is_arg_word(text) {
                return Err(HookError::Arg(text.to_owned()));
            }
            checked.push(text.to_owned());
        }
        Ok(Self {
            bin: bin.to_owned(),
            args: checked,
            guards: Vec::new(),
        })
    }

    /// Append one plain command-line argument (such as a flag or subcommand).
    ///
    /// # Errors
    ///
    /// Returns [`HookError::Arg`] if `arg` is not a plain argument word.
    pub fn arg(mut self, arg: &str) -> Result<Self, HookError> {
        if !is_arg_word(arg) {
            return Err(HookError::Arg(arg.to_owned()));
        }
        self.args.push(arg.to_owned());
        Ok(self)
    }

    /// Require `variable` to be set to a non-empty value before running.
    ///
    /// # Errors
    ///
    /// Returns [`HookError::Variable`] if `variable` is not a valid shell
    /// variable name.
    pub fn require_set(mut self, variable: &str) -> Result<Self, HookError> {
        if !is_variable_name(variable) {
            return Err(HookError::Variable(variable.to_owned()));
        }
        self.guards.push(EnvGuard::Set(variable.to_owned()));
        Ok(self)
    }

    /// Require `variable` to equal `expected` before running.
    ///
    /// # Errors
    ///
    /// Returns [`HookError::Variable`] if `variable` is not a valid shell name.
    /// Returns [`HookError::Expected`] if `expected` is not letters, digits,
    /// `-`, `_`, and `.` starting with a letter or digit.
    pub fn require_equals(mut self, variable: &str, expected: &str) -> Result<Self, HookError> {
        if !is_variable_name(variable) {
            return Err(HookError::Variable(variable.to_owned()));
        }
        if !is_expected_word(expected) {
            return Err(HookError::Expected(expected.to_owned()));
        }
        self.guards.push(EnvGuard::Equals {
            variable: variable.to_owned(),
            expected: expected.to_owned(),
        });
        Ok(self)
    }

    /// Require `variable` to be unset or empty before running.
    ///
    /// # Errors
    ///
    /// Returns [`HookError::Variable`] if `variable` is not a valid shell
    /// variable name.
    pub fn require_unset(mut self, variable: &str) -> Result<Self, HookError> {
        if !is_variable_name(variable) {
            return Err(HookError::Variable(variable.to_owned()));
        }
        self.guards.push(EnvGuard::Unset(variable.to_owned()));
        Ok(self)
    }

    /// The script that installs this hook in `shell`, whose `Script::shell` is
    /// the matching [`Shell`].
    ///
    /// bash runs it from `PROMPT_COMMAND`, as a string or, from bash 5.1, an
    /// array. zsh runs it from `precmd_functions`, and fish on the
    /// `fish_prompt` event. The bash hook returns the exit status it found, so
    /// a prompt command after it still reads the status of the user's last
    /// command.
    #[must_use]
    pub fn script(&self, shell: InitShell) -> Script {
        let text = match shell {
            InitShell::Bash => self.bash(),
            InitShell::Zsh => self.zsh(),
            InitShell::Fish => self.fish(),
        };
        Script {
            shell: shell.into(),
            text,
        }
    }

    fn function(&self) -> String {
        format!("__{}_first_prompt", self.bin.replace('-', "_"))
    }

    fn invocation(&self) -> String {
        if self.args.is_empty() {
            format!("command {}", self.bin)
        } else {
            format!("command {} {}", self.bin, self.args.join(" "))
        }
    }

    fn bash_zsh_condition(&self, bin_check: &str) -> String {
        let mut parts = Vec::with_capacity(self.guards.len() + 1);
        for guard in &self.guards {
            match guard {
                EnvGuard::Set(var) => parts.push(format!("[[ -n ${{{var}-}} ]]")),
                EnvGuard::Equals { variable, expected } => {
                    parts.push(format!("[[ ${{{variable}-}} == {expected} ]]"));
                }
                EnvGuard::Unset(var) => parts.push(format!("[[ -z ${{{var}-}} ]]")),
            }
        }
        parts.push(bin_check.to_owned());
        parts.join(" && ")
    }

    fn fish_condition(&self) -> String {
        let mut parts = Vec::with_capacity(self.guards.len() + 1);
        for guard in &self.guards {
            match guard {
                EnvGuard::Set(var) => parts.push(format!(r#"test -n "${var}""#)),
                EnvGuard::Equals { variable, expected } => {
                    parts.push(format!(r#"test "${variable}" = {expected}"#));
                }
                EnvGuard::Unset(var) => parts.push(format!(r#"test -z "${var}""#)),
            }
        }
        parts.push(format!("command -q {}", self.bin));
        parts.join("; and ")
    }

    fn bash(&self) -> String {
        let bin = &self.bin;
        let function = self.function();
        let condition = self.bash_zsh_condition(&format!("type -P {bin} >/dev/null"));
        let invocation = self.invocation();
        formatdoc! {r#"
            # Load in ~/.bashrc: eval "$({bin} init bash)"
            {function}() {{
                local status=$? declaration
                if [[ -n ${{{function}_ran-}} ]]; then
                    return "${{status}}"
                fi
                {function}_ran=1
                declaration=$(declare -p PROMPT_COMMAND 2>/dev/null)
                if [[ ${{declaration}} == "declare -a"* ]]; then
                    local hooks=() hook
                    for hook in "${{PROMPT_COMMAND[@]}}"; do
                        [[ ${{hook}} == {function} ]] || hooks+=("${{hook}}")
                    done
                    PROMPT_COMMAND=("${{hooks[@]}}")
                else
                    printf -v PROMPT_COMMAND %s "${{PROMPT_COMMAND//{function};/}}"
                fi
                if {condition}; then
                    {invocation}
                fi
                return "${{status}}"
            }}
            {function}_declaration=$(declare -p PROMPT_COMMAND 2>/dev/null)
            if [[ ${{{function}_declaration}} == "declare -a"* ]]; then
                if [[ " ${{PROMPT_COMMAND[*]}} " != *" {function} "* ]]; then
                    PROMPT_COMMAND=({function} "${{PROMPT_COMMAND[@]}}")
                fi
            elif [[ ${{PROMPT_COMMAND-}} != *{function}\;* ]]; then
                printf -v PROMPT_COMMAND %s "{function};${{PROMPT_COMMAND-}}"
            fi
            unset {function}_declaration
            "#}
    }

    fn zsh(&self) -> String {
        let bin = &self.bin;
        let function = self.function();
        let condition = self.bash_zsh_condition(&format!("whence -p {bin} >/dev/null"));
        let invocation = self.invocation();
        formatdoc! {r#"
            # Load in ~/.zshrc: eval "$({bin} init zsh)"
            {function}() {{
                precmd_functions=(${{precmd_functions:#{function}}})
                if {condition}; then
                    {invocation}
                fi
            }}
            if (( ! ${{precmd_functions[(I){function}]:-0}} )); then
                precmd_functions+=({function})
            fi
            "#}
    }

    fn fish(&self) -> String {
        let bin = &self.bin;
        let function = self.function();
        let condition = self.fish_condition();
        let invocation = self.invocation();
        formatdoc! {r"
            # Load in ~/.config/fish/config.fish: {bin} init fish | source
            function {function} --on-event fish_prompt
                functions --erase {function}
                if {condition}
                    {invocation}
                end
            end
            "}
    }
}

fn is_command_word(word: &str) -> bool {
    word.chars()
        .next()
        .is_some_and(|first| first.is_ascii_alphanumeric())
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn is_arg_word(word: &str) -> bool {
    word.chars()
        .next()
        .is_some_and(|first| first.is_ascii_alphanumeric() || first == '-')
        && word.chars().any(|c| c.is_ascii_alphanumeric())
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn is_variable_name(name: &str) -> bool {
    name.chars()
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn is_expected_word(word: &str) -> bool {
    word.chars()
        .next()
        .is_some_and(|first| first.is_ascii_alphanumeric())
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
}

/// A [`Hook`] part that is not a word the shell reads without quoting.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum HookError {
    /// The binary name is not a plain word. Holds the rejected value.
    Bin(String),
    /// The subcommand is not a plain word. Holds the rejected value.
    Subcommand(String),
    /// An argument word is not a plain word. Holds the rejected value.
    Arg(String),
    /// The environment variable name is not a plain word. Holds the rejected
    /// value.
    Variable(String),
    /// The expected environment value is not a plain word. Holds the rejected
    /// value.
    Expected(String),
}

impl fmt::Display for HookError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bin(bin) => write!(
                f,
                "binary name `{bin}` must be letters, digits, `-`, and `_`, starting with a letter or digit"
            ),
            Self::Subcommand(subcommand) => write!(
                f,
                "subcommand `{subcommand}` must be letters, digits, `-`, and `_`, starting with a letter or digit"
            ),
            Self::Arg(arg) => write!(
                f,
                "argument `{arg}` must be letters, digits, `-`, and `_`, starting with a letter, digit, or `-`, and containing a letter or digit"
            ),
            Self::Variable(variable) => write!(
                f,
                "variable `{variable}` must be letters, digits, and `_`, not starting with a digit"
            ),
            Self::Expected(expected) => write!(
                f,
                "expected value `{expected}` must be letters, digits, `-`, `_`, and `.`, starting with a letter or digit"
            ),
        }
    }
}

impl Error for HookError {}

/// A shell the `init` verb takes: the [`Shell`] variants that have a hook.
///
/// PowerShell and elvish have no hook, so `init pwsh` is Clap's invalid-value
/// error and no run-time check sees it. The set is closed, and the enum is
/// deliberately not `#[non_exhaustive]`: a caller matches on every variant, so
/// the compiler shows each place a new hook needs a script. Adding a shell is
/// therefore a breaking release.
///
/// The command-line value is the lowercase name: `bash`, `zsh`, or `fish`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, clap::ValueEnum)]
pub enum InitShell {
    /// Bash.
    Bash,
    /// Zsh.
    Zsh,
    /// Fish.
    Fish,
}

impl From<InitShell> for Shell {
    fn from(shell: InitShell) -> Self {
        match shell {
            InitShell::Bash => Self::Bash,
            InitShell::Zsh => Self::Zsh,
            InitShell::Fish => Self::Fish,
        }
    }
}

/// The `init` verb, flattened into a CLI's subcommands with
/// `#[command(flatten)]`, so its name, help, and argument read the same in
/// every CLI built on ctl-core.
#[derive(Debug, Clone, PartialEq, Eq, clap::Subcommand)]
pub enum InitCommand {
    /// Print the script that hooks this command into your shell.
    Init(InitArgs),
}

impl InitCommand {
    /// The script for the shell the user asked for.
    #[must_use]
    pub fn script(&self, hook: &Hook) -> Script {
        match self {
            Self::Init(args) => hook.script(args.shell),
        }
    }
}

/// The arguments of the `init` verb.
///
/// An argument can join it in a minor release, so a caller reads its fields
/// and never builds one with a struct literal.
#[derive(Debug, Clone, PartialEq, Eq, clap::Args)]
#[non_exhaustive]
pub struct InitArgs {
    /// Shell to hook into: bash, zsh, or fish.
    #[arg(value_enum)]
    pub shell: InitShell,
}
