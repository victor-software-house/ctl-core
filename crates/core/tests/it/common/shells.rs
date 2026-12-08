//! Runs a rendered shell script through its own shell's syntax check, and a
//! bash script through shellcheck too, so a snapshot that the shell cannot
//! read fails its test.
//!
//! The shells and shellcheck are pinned in `mise.test.toml`, the `test`
//! profile, which puts their install directories on the tests' `PATH` locally
//! and in CI's Build and test job. A test that cannot start
//! one fails and names the tool: a check that skips itself when a tool is
//! missing would pass without checking anything.
#![expect(
    clippy::panic,
    reason = "shell syntax check helper panics when test tool cannot spawn"
)]

use std::path::Path;
use std::process::Command;

use ctl_core::fixture::Suite;
use ctl_core::formatdoc;
use ctl_core::shell::Shell;

/// Check `script` as `shell` reads it. `exclude` names the shellcheck codes
/// the bash script may break, each for a reason its caller states; the other
/// shells ignore it.
pub(crate) fn check(shell: Shell, script: &str, exclude: &[&str]) {
    let suite = Suite::new("shell-script");
    match shell {
        Shell::Bash => {
            let path = suite.root().file("script.bash", script);
            run("bash", &["-n"], &path);
            let excluded = format!("--exclude={}", exclude.join(","));
            let mut args = vec!["--shell=bash", "--enable=all"];
            if !exclude.is_empty() {
                args.push(&excluded);
            }
            run("shellcheck", &args, &path);
        }
        Shell::Zsh => run(
            "zsh",
            &["-f", "-n"],
            &suite.root().file("script.zsh", script),
        ),
        Shell::Fish => run(
            "fish",
            &["--no-config", "-n"],
            &suite.root().file("script.fish", script),
        ),
        Shell::PowerShell => {
            let path = suite.root().file("script.ps1", script);
            let harness = suite.root().file("check.ps1", powershell_harness(&path));
            let mut command = Command::new("pwsh");
            command
                .args(["-NoProfile", "-NonInteractive", "-File"])
                .env("DOTNET_SYSTEM_GLOBALIZATION_INVARIANT", "1")
                .env("POWERSHELL_TELEMETRY_OPTOUT", "1")
                .env("POWERSHELL_UPDATECHECK", "Off");
            finish(command, &harness);
        }
        Shell::Elvish => {
            let path = suite.root().file("script.elv", script);
            let harness = suite.root().file("check.elv", elvish_harness(&path));
            run("elvish", &[], &harness);
        }
    }
}

/// A PowerShell file that parses `script` with PowerShell's own parser,
/// prints each parse error, and exits 1 when there is one.
fn powershell_harness(script: &Path) -> String {
    formatdoc! {r"
        $errors = $null
        $null = [System.Management.Automation.Language.Parser]::ParseFile('{script}', [ref]$null, [ref]$errors)
        $errors | ForEach-Object {{ [Console]::Error.WriteLine($_.ToString()) }}
        exit [int]($errors.Count -gt 0)
        ",
        script = script.display(),
    }
}

/// An elvish file that evaluates `script` in a namespace with a stub
/// `edit:completion:arg-completer`. `elvish -compileonly` has no `edit:`
/// outside an interactive session, so it refuses the first line of the
/// script that registers a completer.
fn elvish_harness(script: &Path) -> String {
    formatdoc! {r"
        var stub = (ns [&edit:=(ns [&completion:=(ns [&arg-completer=[&]])])])
        eval (slurp < '{script}') &ns=$stub
        ",
        script = script.display(),
    }
}

/// Run `program` on `path` and fail with its output unless it exits 0.
fn run(program: &str, args: &[&str], path: &Path) {
    let mut command = Command::new(program);
    command.args(args);
    finish(command, path);
}

/// Run `command` with `path` as its last argument and fail with its output
/// unless it exits 0.
fn finish(mut command: Command, path: &Path) {
    let program = command.get_program().to_string_lossy().into_owned();
    let output = command
        .arg(path)
        .output()
        .unwrap_or_else(|error| panic!("start {program}, a tool mise.test.toml pins: {error}"));
    assert!(
        output.status.success(),
        "{}",
        formatdoc! {"
            {program} {args:?} rejected the script:
            {stdout}{stderr}",
            args = command.get_args().collect::<Vec<_>>(),
            stdout = String::from_utf8_lossy(&output.stdout),
            stderr = String::from_utf8_lossy(&output.stderr),
        }
    );
}
