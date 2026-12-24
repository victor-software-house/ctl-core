//! The `init` verb: each shell's script for a toy CLI, its help, and each
//! script running in its own shell on a terminal.
//!
//! Each script and the help are reviewed snapshots in `tests/snapshots`, and
//! each script also passes its own shell's syntax check. The hook tests start
//! bash, zsh, and fish on a pseudo-terminal with a startup file that loads the
//! script twice, wait for three prompts, and read what the fake binary wrote.
use std::env;
use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt as _;

use clap::error::ErrorKind;
use clap::{CommandFactory, Parser};
use ctl_core::fixture::{Root, Suite};
use ctl_core::help;
use ctl_core::prelude::*;
use ctl_core::shell::Shell;
use ctl_core::shell_init::{Hook, HookError, InitCommand, InitShell};
use pty_process::blocking::Command;

use crate::common::shells;
use crate::common::terminal::{PROMPT, Terminal};

#[derive(Parser, Debug)]
#[command(name = "toy-cli", version, about = "toy")]
struct Toy {
    #[command(flatten)]
    output: OutputArgs,
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand, Debug)]
enum Cmd {
    #[command(flatten)]
    Init(InitCommand),
}

const BIN: &str = "toy-cli";
const VARIABLE: &str = "TOY_BLOCK";

#[expect(
    clippy::unwrap_used,
    reason = "a test helper: a failure here is the calling test failing"
)]
fn hook() -> Hook {
    Hook::new(BIN, "pick", VARIABLE).unwrap()
}

#[expect(
    clippy::unwrap_used,
    reason = "a test helper: a failure here is the calling test failing"
)]
fn guarded_hook() -> Hook {
    Hook::command(BIN, ["--startup"])
        .unwrap()
        .require_equals("TOY_TERM", "rex")
        .unwrap()
        .require_set(VARIABLE)
        .unwrap()
        .require_unset("TOY_IDE")
        .unwrap()
}

#[test]
fn a_shell_parses_from_its_name() {
    let toy = Toy::try_parse_from([BIN, "init", "fish"]).unwrap();
    let Cmd::Init(command) = toy.command;
    let InitCommand::Init(args) = &command;
    assert_eq!(args.shell, InitShell::Fish);
    assert_eq!(command.script(&hook()), hook().script(InitShell::Fish));
    assert_eq!(command.script(&hook()).shell, Shell::Fish);
}

#[rstest::rstest]
#[case::powershell("powershell")]
#[case::pwsh("pwsh")]
#[case::elvish("elvish")]
fn unsupported_init_shells_are_rejected(#[case] value: &str) {
    let error = Toy::try_parse_from([BIN, "init", value]).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidValue, "{value}");
}

#[test]
fn the_verb_help_names_the_shells() {
    let command = Toy::command().find_subcommand("init").cloned().unwrap();
    let rendered = help::document(command).render(RenderOptions::new(ColorMode::Never).width(100));
    insta::assert_snapshot!("help", rendered);
}

#[test]
fn a_part_the_shell_would_need_quoted_is_an_error() {
    assert_eq!(
        Hook::new("toy cli", "pick", VARIABLE),
        Err(HookError::Bin("toy cli".to_owned()))
    );
    assert_eq!(
        Hook::new(BIN, "-pick", VARIABLE),
        Err(HookError::Subcommand("-pick".to_owned()))
    );
    assert_eq!(
        Hook::new(BIN, "pick", "1BLOCK"),
        Err(HookError::Variable("1BLOCK".to_owned()))
    );
    assert_eq!(
        Hook::new(BIN, "pick;ls", VARIABLE).unwrap_err().to_string(),
        "subcommand `pick;ls` must be letters, digits, `-`, and `_`, starting with a letter or digit"
    );
}

/// Snapshot the script for `shell`, then check that the shell reads it.
fn assert_script(shell: InitShell, name: &str) {
    assert_hook_script(&hook(), shell, name);
}

fn assert_hook_script(target: &Hook, shell: InitShell, name: &str) {
    let text = target.script(shell).text;
    insta::assert_snapshot!(name, text);
    shells::check(shell.into(), &text, &[]);
}

#[test]
fn bash_runs_the_hook_from_prompt_command() {
    assert_script(InitShell::Bash, "bash");
}

#[test]
fn zsh_runs_the_hook_from_precmd_functions() {
    assert_script(InitShell::Zsh, "zsh");
}

#[test]
fn fish_runs_the_hook_on_the_prompt_event() {
    assert_script(InitShell::Fish, "fish");
}

/// What a hook test sets up around the shell.
#[derive(Clone, Copy)]
enum Setup {
    /// The variable set and the binary on `PATH`: the hook runs.
    Ready,
    /// The variable unset.
    NoVariable,
    /// The binary missing from `PATH`.
    NoBinary,
    /// The binary missing from `PATH`, and a shell function named after it,
    /// which a lookup that also finds functions would take for the binary.
    FunctionOnly,
}

/// bash's prompt command as a string, or as the array bash 5.1 accepts.
#[derive(Clone, Copy)]
enum PromptCommand {
    String,
    Array,
    /// The string, rewritten after the script loads the way bash-preexec
    /// 0.7.0's `__bp_install_after_session_init` does: bash 5.1 and later
    /// append its install command as an array element, which turns the whole
    /// string into element zero, and older bash strips the trailing `;` and
    /// appends it after a newline.
    Preexec,
}

impl PromptCommand {
    /// The startup file's line that sets `PROMPT_COMMAND` before the script
    /// loads.
    fn initial(self) -> &'static str {
        match self {
            Self::String | Self::Preexec => "PROMPT_COMMAND='seen=$?'",
            Self::Array => indoc! {"
                if (( BASH_VERSINFO[0] * 100 + BASH_VERSINFO[1] >= 501 )); then
                    PROMPT_COMMAND=('seen=$?')
                else
                    PROMPT_COMMAND='seen=$?'
                fi"},
        }
    }

    /// The startup file's lines that rewrite `PROMPT_COMMAND` after the
    /// script loads, if any.
    fn rewrite(self) -> &'static str {
        match self {
            Self::String | Self::Array => "",
            Self::Preexec => indoc! {r#"
                if (( BASH_VERSINFO[0] * 100 + BASH_VERSINFO[1] >= 501 )); then
                    PROMPT_COMMAND+=(':')
                else
                    PROMPT_COMMAND="${PROMPT_COMMAND%;}"$'\n'':'
                fi"#},
        }
    }
}

/// Start `shell` on a terminal with a startup file that sets a prompt
/// showing the last exit status, then loads the script twice. Type two
/// lines and `exit`, and return what the fake binary logged and what the
/// shell wrote to the terminal.
///
/// The fake binary logs its arguments and exits 7, so a hook that leaked
/// the binary's status would show `[7]` in the first prompt.
fn run(shell: InitShell, setup: Setup, prompt_command: PromptCommand) -> (String, String) {
    let suite = Suite::new("shell-init");
    let root = suite.scenario("hook");
    let bin = root.path().join("bin");
    match setup {
        Setup::Ready | Setup::NoVariable => fake_binary(&root),
        Setup::NoBinary | Setup::FunctionOnly => {
            root.file("bin/.keep", "");
        }
    }
    let command = shell_command(
        shell,
        &root,
        &startup_function(shell, setup),
        prompt_command,
    );
    let path = env::var("PATH").unwrap_or_default();
    let log = root.path().join("log");
    let mut command = command
        .env("PATH", format!("{}:{path}", bin.display()))
        .env("HOME", root.path())
        .env("TERM", "xterm")
        .env("TOY_LOG", &log);
    match setup {
        Setup::Ready | Setup::NoBinary | Setup::FunctionOnly => {
            command = command.env(VARIABLE, "block-1");
        }
        Setup::NoVariable => {}
    }
    let mut terminal = Terminal::start(command);
    terminal.type_line("true one");
    terminal.type_line("true two");
    let output = terminal.exit();
    (fs::read_to_string(log).unwrap_or_default(), output)
}

/// The shell function the startup file defines before it loads the script:
/// one named like the binary for [`Setup::FunctionOnly`], and none otherwise.
fn startup_function(shell: InitShell, setup: Setup) -> String {
    match (setup, shell) {
        (Setup::Ready | Setup::NoVariable | Setup::NoBinary, _) => String::new(),
        (Setup::FunctionOnly, InitShell::Bash | InitShell::Zsh) => {
            format!(r#"{BIN}() {{ echo function >> "$TOY_LOG"; }}"#)
        }
        (Setup::FunctionOnly, InitShell::Fish) => {
            format!("function {BIN}; echo function >> $TOY_LOG; end")
        }
    }
}

/// Write `shell`'s startup file under `root`, with `function` and two loads
/// of the script, and return the command that starts the shell on it with
/// an empty environment.
///
/// bash keeps its system rc file under `--rcfile`, and only `--norc` drops
/// it, which drops the test's rc file too. A system rc file can reset `PATH`:
/// NixOS's `/etc/bashrc` sources `/etc/profile` when the environment is
/// empty, which removes the fake binary's directory. `NOSYSBASHRC` makes that
/// file return at once, and bash builds that read no system rc file ignore it.
fn shell_command(
    shell: InitShell,
    root: &Root<'_>,
    function: &str,
    prompt_command: PromptCommand,
) -> Command {
    let script = root.file("init", hook().script(shell).text);
    let script = script.display();
    match shell {
        InitShell::Bash => {
            let initial = prompt_command.initial();
            let rewrite = prompt_command.rewrite();
            let rc = root.file(
                "bashrc",
                indoc::formatdoc! {"
                    {initial}
                    PS1='[${{seen-}}] {PROMPT}'
                    {function}
                    source '{script}'
                    source '{script}'
                    {rewrite}
                    "},
            );
            Command::new("bash")
                .env_clear()
                .env("NOSYSBASHRC", "1")
                .arg("--noprofile")
                .arg("--rcfile")
                .arg(rc)
                .arg("-i")
        }
        InitShell::Zsh => {
            root.file(
                ".zshrc",
                indoc::formatdoc! {"
                    PROMPT='[%?] {PROMPT}'
                    {function}
                    source '{script}'
                    source '{script}'
                    "},
            );
            Command::new("zsh")
                .env_clear()
                .arg("-d")
                .arg("-i")
                .env("ZDOTDIR", root.path())
        }
        InitShell::Fish => Command::new("fish")
            .env_clear()
            .arg("--no-config")
            .arg("-i")
            .arg("--init-command")
            .arg(indoc::formatdoc! {"
                function fish_prompt; printf '[%s] {PROMPT}' $status; end
                {function}
                source '{script}'
                source '{script}'"})
            .env("fish_features", "no-query-term"),
    }
}

#[expect(clippy::panic, reason = "test fixture helper panics on chmod failure")]
fn fake_binary(root: &Root<'_>) {
    let path = root.file(
        format!("bin/{BIN}"),
        indoc! {r#"
            #!/bin/sh
            echo "$*" >> "$TOY_LOG"
            exit 7
            "#},
    );
    fs::set_permissions(&path, Permissions::from_mode(0o755))
        .unwrap_or_else(|error| panic!("make {} executable: {error}", path.display()));
}

/// The hook ran once, and the first prompt still showed status 0.
fn assert_ran_once(shell: InitShell, prompt_command: PromptCommand) {
    let (log, output) = run(shell, Setup::Ready, prompt_command);
    assert_eq!(log, "pick\n", "{output}");
    assert!(output.contains(&format!("[0] {PROMPT}")), "{output}");
    assert!(!output.contains(&format!("[7] {PROMPT}")), "{output}");
}

/// The hook ran nothing and printed no error.
fn assert_skipped(shell: InitShell, setup: Setup) {
    let (log, output) = run(shell, setup, PromptCommand::String);
    assert_eq!(log, "", "{output}");
    assert!(!output.contains("not found"), "{output}");
    assert!(!output.contains("Unknown command"), "{output}");
}

#[test]
fn bash_runs_the_hook_once_from_a_string() {
    assert_ran_once(InitShell::Bash, PromptCommand::String);
}

#[test]
fn bash_runs_the_hook_once_from_an_array() {
    assert_ran_once(InitShell::Bash, PromptCommand::Array);
}

#[test]
fn bash_runs_the_hook_once_after_bash_preexec_rewrites_the_prompt_command() {
    assert_ran_once(InitShell::Bash, PromptCommand::Preexec);
}

#[test]
fn zsh_runs_the_hook_once() {
    assert_ran_once(InitShell::Zsh, PromptCommand::String);
}

#[test]
fn fish_runs_the_hook_once() {
    assert_ran_once(InitShell::Fish, PromptCommand::String);
}

#[test]
fn no_shell_runs_the_hook_without_its_variable() {
    for shell in [InitShell::Bash, InitShell::Zsh, InitShell::Fish] {
        assert_skipped(shell, Setup::NoVariable);
    }
}

#[test]
fn no_shell_runs_the_hook_without_the_binary() {
    for shell in [InitShell::Bash, InitShell::Zsh, InitShell::Fish] {
        assert_skipped(shell, Setup::NoBinary);
    }
}

#[test]
fn no_shell_takes_a_function_for_the_binary() {
    for shell in [InitShell::Bash, InitShell::Zsh, InitShell::Fish] {
        assert_skipped(shell, Setup::FunctionOnly);
    }
}

#[test]
fn command_and_guard_builders_validate_plain_words() {
    assert_eq!(
        Hook::command("toy cli", ["--startup"]),
        Err(HookError::Bin("toy cli".to_owned()))
    );
    assert_eq!(
        Hook::command(BIN, ["--startup;id"]),
        Err(HookError::Arg("--startup;id".to_owned()))
    );
    assert_eq!(
        Hook::command(BIN, ["--"]),
        Err(HookError::Arg("--".to_owned()))
    );
    assert_eq!(
        Hook::command(BIN, ["--startup"]).unwrap().arg("bad arg"),
        Err(HookError::Arg("bad arg".to_owned()))
    );
    assert_eq!(
        Hook::command(BIN, ["--startup"])
            .unwrap()
            .require_set("1BAD"),
        Err(HookError::Variable("1BAD".to_owned()))
    );
    assert_eq!(
        Hook::command(BIN, ["--startup"])
            .unwrap()
            .require_equals("TOY_TERM", "rex*"),
        Err(HookError::Expected("rex*".to_owned()))
    );
    assert_eq!(
        Hook::command(BIN, ["--startup"])
            .unwrap()
            .require_equals("TOY_TERM", "-rex"),
        Err(HookError::Expected("-rex".to_owned()))
    );
    assert_eq!(
        Hook::command(BIN, ["--startup"])
            .unwrap()
            .require_unset("BAD-VAR"),
        Err(HookError::Variable("BAD-VAR".to_owned()))
    );
    let multi = Hook::command(BIN, ["resume"])
        .unwrap()
        .arg("--startup")
        .unwrap();
    assert!(
        multi
            .script(InitShell::Zsh)
            .text
            .contains(&format!("command {BIN} resume --startup\n"))
    );
}

#[rstest::rstest]
fn plain_command_hook_renders_valid_script(
    #[values(InitShell::Bash, InitShell::Zsh, InitShell::Fish)] shell: InitShell,
) {
    let plain = Hook::command(BIN, Vec::<&str>::new()).unwrap();
    let script = plain.script(shell).text;
    assert!(script.contains(&format!("command {BIN}\n")), "{script}");
    shells::check(shell.into(), &script, &[]);
}

#[test]
fn guarded_bash_script_matches_snapshot_and_shellcheck() {
    assert_hook_script(&guarded_hook(), InitShell::Bash, "guarded_bash");
}

#[test]
fn guarded_zsh_script_matches_snapshot_and_syntax() {
    assert_hook_script(&guarded_hook(), InitShell::Zsh, "guarded_zsh");
}

#[test]
fn guarded_fish_script_matches_snapshot_and_syntax() {
    assert_hook_script(&guarded_hook(), InitShell::Fish, "guarded_fish");
}

fn run_guarded(shell: InitShell, envs: &[(&str, &str)]) -> (String, String) {
    let suite = Suite::new("shell-init-guarded");
    let root = suite.scenario("hook");
    let bin = root.path().join("bin");
    fake_binary(&root);
    let script = root.file("init", guarded_hook().script(shell).text);
    let script = script.display();
    let mut command = match shell {
        InitShell::Bash => {
            let rc = root.file(
                "bashrc",
                indoc::formatdoc! {"
                    PROMPT_COMMAND='seen=$?'
                    PS1='[${{seen-}}] {PROMPT}'
                    source '{script}'
                    source '{script}'
                    "},
            );
            Command::new("bash")
                .env_clear()
                .env("NOSYSBASHRC", "1")
                .arg("--noprofile")
                .arg("--rcfile")
                .arg(rc)
                .arg("-i")
        }
        InitShell::Zsh => {
            root.file(
                ".zshrc",
                indoc::formatdoc! {"
                    PROMPT='[%?] {PROMPT}'
                    source '{script}'
                    source '{script}'
                    "},
            );
            Command::new("zsh")
                .env_clear()
                .arg("-d")
                .arg("-i")
                .env("ZDOTDIR", root.path())
        }
        InitShell::Fish => Command::new("fish")
            .env_clear()
            .arg("--no-config")
            .arg("-i")
            .arg("--init-command")
            .arg(indoc::formatdoc! {"
                function fish_prompt; printf '[%s] {PROMPT}' $status; end
                source '{script}'
                source '{script}'"})
            .env("fish_features", "no-query-term"),
    };
    let path = env::var("PATH").unwrap_or_default();
    let log = root.path().join("log");
    command = command
        .env("PATH", format!("{}:{path}", bin.display()))
        .env("HOME", root.path())
        .env("TERM", "xterm")
        .env("TOY_LOG", &log);
    for (key, value) in envs {
        command = command.env(key, value);
    }
    let mut terminal = Terminal::start(command);
    terminal.type_line("true one");
    terminal.type_line("true two");
    let output = terminal.exit();
    (fs::read_to_string(log).unwrap_or_default(), output)
}

#[rstest::rstest]
fn guarded_hook_runs_when_every_env_guard_passes(
    #[values(InitShell::Bash, InitShell::Zsh, InitShell::Fish)] shell: InitShell,
) {
    let (log, output) = run_guarded(shell, &[("TOY_TERM", "rex"), (VARIABLE, "block-1")]);
    assert_eq!(log, "--startup\n", "{shell:?}: {output}");
    assert!(
        output.contains(&format!("[0] {PROMPT}")),
        "{shell:?}: {output}"
    );
}

#[rstest::rstest]
fn guarded_hook_skips_when_an_env_guard_fails(
    #[values(InitShell::Bash, InitShell::Zsh, InitShell::Fish)] shell: InitShell,
    #[values(
        &[("TOY_TERM", "vscode"), (VARIABLE, "block-1")][..],
        &[(VARIABLE, "block-1")][..],
        &[("TOY_TERM", "rex"), (VARIABLE, "block-1"), ("TOY_IDE", "ide")][..],
        &[("TOY_TERM", "rex")][..],
    )]
    rejected: &[(&str, &str)],
) {
    let (log, output) = run_guarded(shell, rejected);
    assert_eq!(log, "", "{shell:?} {rejected:?}: {output}");
    assert_eq!(
        (
            output.contains("not found"),
            output.contains("Unknown command"),
        ),
        (false, false),
        "{shell:?}: {output}"
    );
}
