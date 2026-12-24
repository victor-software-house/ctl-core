//! Missing-required-argument suggestions for custom CLIs and built-in
//! `completion <SHELL>` shell detection.

use clap::{Parser, Subcommand, ValueEnum};
use ctl_core::prelude::*;
use serde::Serialize;

use crate::common::child::{self, Scope};

const SCOPE: Scope = Scope::new("CTL_CORE_SUGGEST_CHILD", "missing_suggestions");

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
enum DeployTarget {
    Staging,
    Production,
}

#[derive(Parser, Debug)]
#[command(name = "toy", version, about = "toy")]
struct Cli {
    #[command(flatten)]
    output: OutputArgs,
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand, Debug)]
enum Cmd {
    /// Deploy to an environment.
    Deploy {
        /// Target environment name.
        #[arg(long)]
        env: String,
    },
    /// Promote a release to a target.
    Promote {
        /// Target cluster.
        #[arg(value_enum)]
        target: DeployTarget,
    },
    /// Echo a required positional message.
    Echo {
        /// Text to print.
        message: String,
    },
}

#[derive(Serialize)]
struct Done;

impl Present for Done {
    fn present(&self) -> Document {
        Document::new().paragraph("done")
    }
}

fn app_with_suggesters() -> App<Cli> {
    App::<Cli>::new("toy")
        .view(|cli| cli.output.view())
        .suggest_missing(["deploy"], "env", |ctx| {
            vec![
                ctx.suggestion("staging")
                    .label("default environment")
                    .note("set TOY_ENV to skip passing --env"),
            ]
        })
        .suggest_missing_for::<DeployTarget>(|ctx| {
            vec![ctx.suggestion("staging").label("safest target")]
        })
        .suggest_missing(["echo"], "message", |ctx| {
            vec![ctx.suggestion("hello world")]
        })
}

#[test]
fn path_suggester_renders_pretty_try_block_and_keeps_exit_code_2() {
    let test = "path_suggester_renders_pretty_try_block_and_keeps_exit_code_2";
    let Some(output) = child::in_child(SCOPE, test, &[]) else {
        let code = app_with_suggesters().run_from(["toy", "deploy"], |_| Ok(Done));
        assert_eq!(code, ExitCode::from(2));
        return;
    };
    let stderr = String::from_utf8_lossy(&output.stderr);
    let (_, try_block) = stderr
        .split_once("try:")
        .expect("pretty error includes try block");
    let lines: Vec<&str> = try_block.lines().collect();
    assert_eq!(
        lines,
        vec![
            "",
            "  toy deploy --env staging  (default environment)",
            "    set TOY_ENV to skip passing --env",
        ]
    );
}

#[test]
fn path_suggester_populates_ansi_free_json_suggestions() {
    let test = "path_suggester_populates_ansi_free_json_suggestions";
    let Some(output) = child::in_child(SCOPE, test, &[("CLICOLOR_FORCE", "1")]) else {
        let code =
            app_with_suggesters().run_from(["toy", "deploy", "--format", "json"], |_| Ok(Done));
        assert_eq!(code, ExitCode::from(2));
        return;
    };
    let stderr = String::from_utf8(output.stderr).expect("valid utf-8 stderr");
    assert!(!stderr.contains('\u{1b}'), "JSON error carries no ANSI");
    let envelope: Envelope<serde_json::Value> =
        serde_json::from_str(&stderr).expect("valid error envelope JSON");
    let Envelope::Err {
        error,
        schema_version: _,
        ..
    } = envelope
    else {
        panic!("expected error envelope, got {envelope:?}");
    };
    assert_eq!(error.code.as_deref(), Some("usage"));
    let parse = error.parse.expect("parse failure populated");
    assert_eq!(parse.reason, "missing_required_argument");
    assert_eq!(
        parse.suggestions,
        vec![
            Suggestion::new("staging", "toy deploy --env staging")
                .label("default environment")
                .note("set TOY_ENV to skip passing --env"),
        ]
    );
}

#[test]
fn type_suggester_matches_typed_positional_argument() {
    let test = "type_suggester_matches_typed_positional_argument";
    let Some(output) = child::in_child(SCOPE, test, &[]) else {
        let code = app_with_suggesters().run_from(["toy", "promote", "--json"], |_| Ok(Done));
        assert_eq!(code, ExitCode::from(2));
        return;
    };
    let envelope: Envelope<serde_json::Value> =
        serde_json::from_slice(&output.stderr).expect("valid error envelope JSON");
    let Envelope::Err {
        error,
        schema_version: _,
        ..
    } = envelope
    else {
        panic!("expected error envelope, got {envelope:?}");
    };
    let parse = error.parse.expect("parse failure populated");
    assert_eq!(
        parse.suggestions,
        vec![Suggestion::new("staging", "toy promote staging").label("safest target")]
    );
}

#[test]
fn command_line_quotes_values_with_whitespace() {
    let test = "command_line_quotes_values_with_whitespace";
    let Some(output) = child::in_child(SCOPE, test, &[]) else {
        let code = app_with_suggesters().run_from(["toy", "echo", "--json"], |_| Ok(Done));
        assert_eq!(code, ExitCode::from(2));
        return;
    };
    let envelope: Envelope<serde_json::Value> =
        serde_json::from_slice(&output.stderr).expect("valid error envelope JSON");
    let Envelope::Err {
        error,
        schema_version: _,
        ..
    } = envelope
    else {
        panic!("expected error envelope, got {envelope:?}");
    };
    let parse = error.parse.expect("parse failure populated");
    assert_eq!(
        parse.suggestions,
        vec![Suggestion::new("hello world", "toy echo 'hello world'")]
    );
}

#[test]
fn empty_suggester_leaves_pretty_and_json_errors_unchanged() {
    let test = "empty_suggester_leaves_pretty_and_json_errors_unchanged";
    let Some(output) = child::in_child(SCOPE, test, &[]) else {
        let app = App::<Cli>::new("toy")
            .view(|cli| cli.output.view())
            .suggest_missing(["deploy"], "env", |_| Vec::new());
        let code = app.run_from(["toy", "deploy", "--json"], |_| Ok(Done));
        assert_eq!(code, ExitCode::from(2));
        return;
    };
    let raw: serde_json::Value =
        serde_json::from_slice(&output.stderr).expect("valid error envelope JSON");
    assert!(
        raw["error"]["parse"].get("suggestions").is_none(),
        "empty suggestions omitted from JSON: {raw}"
    );
}

#[cfg(feature = "completion")]
mod completion_suggestions {
    use std::iter;

    use clap::{Parser, Subcommand};
    use ctl_core::completion::CompletionCommand;
    use ctl_core::prelude::*;
    use ctl_core::shell::{self, Script};

    use crate::common::child::{self, Scope};

    const COMP_SCOPE: Scope = Scope::new(
        "CTL_CORE_COMPLETION_SUGGEST_CHILD",
        "missing_suggestions::completion_suggestions",
    );

    #[derive(Parser, Debug)]
    #[command(name = "toy", version, about = "toy")]
    struct CompletionCli {
        #[command(flatten)]
        output: OutputArgs,
        #[command(subcommand)]
        command: CompletionCmd,
    }

    #[derive(Subcommand, Debug)]
    enum CompletionCmd {
        #[command(flatten)]
        Completion(CompletionCommand),
    }

    fn run_completion(args: &[&str]) -> ExitCode {
        App::<CompletionCli>::new("toy")
            .completion()
            .view(|cli| match cli.command {
                CompletionCmd::Completion(_) => shell::view(cli.output.format),
            })
            .run_from(iter::once("toy").chain(args.iter().copied()), |cli| {
                let CompletionCmd::Completion(command) = cli.command;
                let script: Script = command.script("toy")?;
                Ok(script)
            })
    }

    #[test]
    fn completion_missing_shell_suggests_login_shell_from_env() {
        let test = "completion_missing_shell_suggests_login_shell_from_env";
        let Some(output) = child::in_child(COMP_SCOPE, test, &[("SHELL", "/bin/zsh")]) else {
            let code = run_completion(&["completion", "--json"]);
            assert_eq!(code, ExitCode::from(2));
            return;
        };
        let envelope: Envelope<serde_json::Value> =
            serde_json::from_slice(&output.stderr).expect("valid error envelope JSON");
        let Envelope::Err {
            error,
            schema_version: _,
            ..
        } = envelope
        else {
            panic!("expected error envelope, got {envelope:?}");
        };
        let parse = error.parse.expect("parse failure populated");
        assert_eq!(
            parse.suggestions,
            vec![
                Suggestion::new("zsh", "toy completion zsh")
                    .label("login shell")
                    .note("add `source <(toy completion zsh)` to ~/.zshrc"),
            ]
        );
    }

    #[test]
    fn completion_missing_shell_falls_back_silently_when_shell_unknown() {
        let test = "completion_missing_shell_falls_back_silently_when_shell_unknown";
        let Some(output) = child::in_child(COMP_SCOPE, test, &[("SHELL", "/usr/bin/nu")]) else {
            let code = run_completion(&["completion", "--json"]);
            assert_eq!(code, ExitCode::from(2));
            return;
        };
        let raw: serde_json::Value =
            serde_json::from_slice(&output.stderr).expect("valid error envelope JSON");
        assert!(
            raw["error"]["parse"].get("suggestions").is_none(),
            "unknown shell omits suggestions: {raw}"
        );
    }

    #[test]
    fn completion_missing_shell_falls_back_silently_when_shell_unset() {
        let test = "completion_missing_shell_falls_back_silently_when_shell_unset";
        let Some(mut cmd) = child::command(COMP_SCOPE, test, &[]) else {
            let code = run_completion(&["completion", "--json"]);
            assert_eq!(code, ExitCode::from(2));
            return;
        };
        let output = cmd.env_remove("SHELL").output().expect("spawn child");
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let raw: serde_json::Value =
            serde_json::from_slice(&output.stderr).expect("valid error envelope JSON");
        assert!(
            raw["error"]["parse"].get("suggestions").is_none(),
            "unset SHELL omits suggestions: {raw}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn completion_missing_shell_reports_both_running_and_login_in_nested_shell() {
        use std::env;
        use std::process::Command;

        let test = "completion_missing_shell_reports_both_running_and_login_in_nested_shell";
        if COMP_SCOPE.is_child(test) {
            let code = run_completion(&["completion", "--json"]);
            assert_eq!(code, ExitCode::from(2));
            return;
        }
        let exe = env::current_exe().expect("test binary");
        let exact = COMP_SCOPE.exact_name(test);
        // Trailing status assignment keeps bash as the parent process instead
        // of optimizing the final command into an exec.
        let output = Command::new("bash")
            .args([
                "-c",
                r#""$1" --exact "$2" --nocapture --test-threads=1; status=$?; exit "$status""#,
                "_",
            ])
            .arg(&exe)
            .arg(&exact)
            .env(COMP_SCOPE.variable(), test)
            .env("SHELL", "/bin/zsh")
            .env_remove("COMPLETE")
            .env_remove("CLICOLOR_FORCE")
            .env_remove("FORCE_COLOR")
            .output()
            .expect("spawn nested bash");
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let envelope: Envelope<serde_json::Value> =
            serde_json::from_slice(&output.stderr).expect("valid error envelope JSON");
        let Envelope::Err {
            error,
            schema_version: _,
            ..
        } = envelope
        else {
            panic!("expected error envelope, got {envelope:?}");
        };
        let parse = error.parse.expect("parse failure populated");
        assert_eq!(
            parse.suggestions,
            vec![
                Suggestion::new("zsh", "toy completion zsh")
                    .label("login shell")
                    .note("add `source <(toy completion zsh)` to ~/.zshrc"),
                Suggestion::new("bash", "toy completion bash")
                    .label("running shell")
                    .note("add `source <(toy completion bash)` to ~/.bashrc"),
            ]
        );
    }
}
