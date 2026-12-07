//! `env_prefix` reads flags from the environment, and `env_under_flags` keeps
//! the command line above them.
//!
//! Clap reads a variable when the command is built, and edition 2024 makes
//! `set_var` unsafe, so each case reruns this test binary as a child with the
//! variables set, and the child asserts what it parsed.
use std::ffi::OsString;
use std::process::Command as Process;
use std::{env, iter};

use clap::error::ErrorKind;
use clap::{CommandFactory, FromArgMatches, Parser};
use ctl_core::flags::env_under_flags;
#[cfg(feature = "help")]
use ctl_core::help;
use ctl_core::parser::apply_defaults;
use ctl_core::prelude::*;

#[cfg(feature = "app")]
use crate::common::child;

#[derive(Parser, Debug)]
#[command(version, about = "toy", env_prefix = "ENVTOY")]
struct Toy {
    #[command(flatten)]
    output: OutputArgs,
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand, Debug)]
enum Cmd {
    Prepare {
        #[arg(long, default_value = ".config/ver.toml")]
        config: String,
        #[command(flatten)]
        dry: DryRunArgs,
        #[arg(long, overrides_with = "no_pr")]
        pr: bool,
        #[arg(long, overrides_with = "pr")]
        no_pr: bool,
        #[arg(long, conflicts_with = "before")]
        after: Option<String>,
        #[arg(long)]
        before: Option<String>,
        #[arg(long, conflicts_with = "check")]
        frozen: bool,
        #[arg(long)]
        check: bool,
        #[command(flatten)]
        bump: Bump,
    },
    Show {
        #[arg(long)]
        config: Option<String>,
        #[arg(long, exclusive = true)]
        list: bool,
    },
}

#[derive(Args, Debug)]
#[group(multiple = false)]
struct Bump {
    #[arg(long)]
    major: bool,
    #[arg(long)]
    minor: bool,
}

const CHILD: &str = "CTL_CORE_ENV_FLAGS_CHILD";

/// Parse as `App` does: the parser defaults, then the variables under the
/// command line.
fn try_parse(args: &[&str]) -> Result<Toy, clap::Error> {
    let raw = iter::once("toy")
        .chain(args.iter().copied())
        .map(OsString::from)
        .collect::<Vec<_>>();
    let matches =
        env_under_flags(apply_defaults(Toy::command()), &raw)?.try_get_matches_from(&raw)?;
    Toy::from_arg_matches(&matches)
}

#[expect(
    clippy::expect_used,
    reason = "a test helper: a failure here is the calling test failing"
)]
fn parse(args: &[&str]) -> Toy {
    try_parse(args).expect("parse")
}

/// Run `test` in a child with `vars` set, or report `true` when this process
/// is that child and should assert.
#[expect(
    clippy::expect_used,
    reason = "a test helper: a failure here is the calling test failing"
)]
fn in_child(test: &str, vars: &[(&str, &str)]) -> bool {
    if env::var_os(CHILD).as_deref() == Some(test.as_ref()) {
        return true;
    }
    let exact = format!("env_flags::{test}");
    let output = Process::new(env::current_exe().expect("test binary"))
        .args(["--exact", &exact, "--nocapture", "--test-threads=1"])
        .env(CHILD, test)
        .env_remove("ENVTOY_FORMAT")
        .env_remove("ENVTOY_JSON")
        .env_remove("ENVTOY_CONFIG")
        .env_remove("ENVTOY_DRY_RUN")
        .env_remove("ENVTOY_PR")
        .env_remove("ENVTOY_AFTER")
        .env_remove("ENVTOY_BEFORE")
        .env_remove("ENVTOY_FROZEN")
        .env_remove("ENVTOY_CHECK")
        .env_remove("ENVTOY_MAJOR")
        .env_remove("ENVTOY_MINOR")
        .env_remove("ENVTOY_LIST")
        .env_remove("ENVTOY_STREAM")
        .envs(vars.iter().copied())
        .output()
        .expect("spawn child");
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    false
}

#[expect(
    clippy::panic,
    clippy::rest_pattern_accessible_field,
    reason = "test extractor inspects one Cmd::Prepare field group at a time"
)]
fn config(toy: &Toy) -> (&str, bool) {
    match &toy.command {
        Cmd::Prepare { config, dry, .. } => (config.as_str(), dry.dry_run),
        Cmd::Show { .. } => panic!("not prepare"),
    }
}

#[test]
fn a_variable_sets_a_subcommand_option_and_a_shared_flag() {
    if !in_child(
        "a_variable_sets_a_subcommand_option_and_a_shared_flag",
        &[("ENVTOY_CONFIG", "ci/ver.yaml"), ("ENVTOY_DRY_RUN", "true")],
    ) {
        return;
    }
    assert_eq!(config(&parse(&["prepare"])), ("ci/ver.yaml", true));
}

#[test]
fn a_variable_sets_stream() {
    if !in_child("a_variable_sets_stream", &[("ENVTOY_STREAM", "true")]) {
        return;
    }
    assert!(parse(&["show"]).output.stream);
}

#[test]
fn the_flag_wins_over_its_variable() {
    if !in_child(
        "the_flag_wins_over_its_variable",
        &[("ENVTOY_CONFIG", "ci/ver.yaml"), ("ENVTOY_FORMAT", "json")],
    ) {
        return;
    }
    let toy = parse(&["--format", "pretty", "prepare", "--config", "own.yaml"]);
    assert_ne!(toy.output.format, Some(FormatName::JSON));
    assert_eq!(config(&toy).0, "own.yaml");
}

#[test]
fn json_and_format_on_the_command_line_beat_each_other_s_variable() {
    if !in_child(
        "json_and_format_on_the_command_line_beat_each_other_s_variable",
        &[("ENVTOY_JSON", "true")],
    ) {
        return;
    }
    assert_eq!(parse(&["prepare"]).output.format, Some(FormatName::JSON));
    assert_ne!(
        parse(&["--format", "pretty", "prepare"]).output.format,
        Some(FormatName::JSON)
    );
}

#[test]
fn json_on_the_command_line_beats_the_format_variable() {
    if !in_child(
        "json_on_the_command_line_beats_the_format_variable",
        &[("ENVTOY_FORMAT", "pretty")],
    ) {
        return;
    }
    assert_eq!(
        parse(&["--json", "prepare"]).output.format,
        Some(FormatName::JSON)
    );
}

/// Only `App` knows the variable names of every registered format, so it
/// refuses two variables that name different formats, where the flag structs
/// alone report the pair as `--format` and `--json`.
#[cfg(feature = "app")]
#[test]
fn two_variables_naming_different_formats_are_a_usage_error() {
    #[derive(serde::Serialize)]
    struct Done;

    impl Present for Done {
        fn present(&self) -> Document {
            Document::new()
        }
    }

    let test = "two_variables_naming_different_formats_are_a_usage_error";
    let Some(output) = child::in_child(
        child::Scope::new("CTL_CORE_ENV_FLAGS_APP_CHILD", "env_flags"),
        test,
        &[("ENVTOY_FORMAT", "pretty"), ("ENVTOY_JSON", "true")],
    ) else {
        let code =
            child::case(|| App::<Toy>::new("toy").run_from(["toy", "prepare"], |_| Ok(Done)));
        assert_eq!(code, ExitCode::from(2));
        return;
    };
    assert_eq!(child::case_stdout(&output), "");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let missing: Vec<_> = ["ENVTOY_FORMAT", "ENVTOY_JSON"]
        .into_iter()
        .filter(|needle| !stderr.contains(needle))
        .collect();
    assert!(missing.is_empty(), "missing {missing:?} in {stderr}");
}

#[test]
fn two_variables_naming_different_formats_are_refused_by_the_flag_structs() {
    if !in_child(
        "two_variables_naming_different_formats_are_refused_by_the_flag_structs",
        &[("ENVTOY_FORMAT", "pretty"), ("ENVTOY_JSON", "true")],
    ) {
        return;
    }
    let Err(error) = try_parse(&["prepare"]) else {
        panic!("two format variables parsed");
    };
    assert_eq!(error.kind(), ErrorKind::ArgumentConflict);
    assert_eq!(
        parse(&["--json", "prepare"]).output.format,
        Some(FormatName::JSON)
    );
}

#[test]
fn a_global_flag_reads_its_variable() {
    if !in_child(
        "a_global_flag_reads_its_variable",
        &[("ENVTOY_FORMAT", "json")],
    ) {
        return;
    }
    assert_eq!(parse(&["prepare"]).output.format, Some(FormatName::JSON));
}

#[test]
fn a_global_flag_after_the_subcommand_beats_its_variable() {
    if !in_child(
        "a_global_flag_after_the_subcommand_beats_its_variable",
        &[("ENVTOY_FORMAT", "json")],
    ) {
        return;
    }
    assert_ne!(
        parse(&["prepare", "--format", "pretty"]).output.format,
        Some(FormatName::JSON)
    );
}

#[test]
fn an_empty_variable_is_unset_and_false_is_false() {
    if !in_child(
        "an_empty_variable_is_unset_and_false_is_false",
        &[("ENVTOY_CONFIG", ""), ("ENVTOY_DRY_RUN", "false")],
    ) {
        return;
    }
    assert_eq!(config(&parse(&["prepare"])), (".config/ver.toml", false));
}

#[expect(
    clippy::panic,
    clippy::rest_pattern_accessible_field,
    reason = "test extractor inspects one Cmd::Prepare field group at a time"
)]
fn pr(toy: &Toy) -> (bool, bool) {
    match &toy.command {
        Cmd::Prepare { pr, no_pr, .. } => (*pr, *no_pr),
        Cmd::Show { .. } => panic!("not prepare"),
    }
}

#[test]
fn a_negation_on_the_command_line_beats_the_variable() {
    if !in_child(
        "a_negation_on_the_command_line_beats_the_variable",
        &[("ENVTOY_PR", "true")],
    ) {
        return;
    }
    assert_eq!(pr(&parse(&["prepare"])), (true, false));
    assert_eq!(pr(&parse(&["prepare", "--no-pr"])), (false, true));
    assert_eq!(pr(&parse(&["prepare", "--no-pr", "--pr"])), (true, false));
}

#[test]
fn the_positive_side_on_the_command_line_beats_the_variable() {
    if !in_child(
        "the_positive_side_on_the_command_line_beats_the_variable",
        &[("ENVTOY_PR", "false")],
    ) {
        return;
    }
    assert_eq!(pr(&parse(&["prepare"])), (false, false));
    assert_eq!(pr(&parse(&["prepare", "--pr"])), (true, false));
    assert_eq!(pr(&parse(&["prepare", "--pr", "--no-pr"])), (false, true));
}

#[expect(
    clippy::panic,
    clippy::rest_pattern_accessible_field,
    reason = "test extractor inspects one Cmd::Prepare field group at a time"
)]
fn range(toy: &Toy) -> (Option<&str>, Option<&str>) {
    match &toy.command {
        Cmd::Prepare { after, before, .. } => (after.as_deref(), before.as_deref()),
        Cmd::Show { .. } => panic!("not prepare"),
    }
}

#[test]
fn a_conflicting_flag_beats_the_variable() {
    if !in_child(
        "a_conflicting_flag_beats_the_variable",
        &[("ENVTOY_AFTER", "a1")],
    ) {
        return;
    }
    assert_eq!(range(&parse(&["prepare"])), (Some("a1"), None));
    assert_eq!(
        range(&parse(&["prepare", "--before", "b1"])),
        (None, Some("b1"))
    );
}

#[test]
fn two_conflicting_variables_are_refused_by_name() {
    if !in_child(
        "two_conflicting_variables_are_refused_by_name",
        &[("ENVTOY_AFTER", "a1"), ("ENVTOY_BEFORE", "b1")],
    ) {
        return;
    }
    let Err(error) = try_parse(&["prepare"]) else {
        panic!("two conflicting variables parsed");
    };
    assert_eq!(error.kind(), ErrorKind::ArgumentConflict);
    let message = error.to_string();
    let missing: Vec<_> = ["ENVTOY_AFTER", "ENVTOY_BEFORE"]
        .into_iter()
        .filter(|needle| !message.contains(needle))
        .collect();
    assert!(missing.is_empty(), "missing {missing:?} in {message}");
    assert_eq!(
        range(&parse(&["prepare", "--after", "a2"])),
        (Some("a2"), None),
        "the command line settles the conflict"
    );
}

#[expect(
    clippy::panic,
    clippy::rest_pattern_accessible_field,
    reason = "test extractor inspects one Cmd::Prepare field group at a time"
)]
fn lock(toy: &Toy) -> (bool, bool) {
    match &toy.command {
        Cmd::Prepare { frozen, check, .. } => (*frozen, *check),
        Cmd::Show { .. } => panic!("not prepare"),
    }
}

#[test]
fn a_false_flag_variable_cannot_conflict() {
    if !in_child(
        "a_false_flag_variable_cannot_conflict",
        &[("ENVTOY_CHECK", "false")],
    ) {
        return;
    }
    assert_eq!(lock(&parse(&["prepare", "--frozen"])), (true, false));
}

#[cfg(feature = "app")]
#[test]
fn app_puts_the_command_line_above_the_variables() {
    use std::cell::Cell;
    use std::rc::Rc;

    #[derive(serde::Serialize)]
    struct Done;

    impl Present for Done {
        fn present(&self) -> Document {
            Document::new()
        }
    }

    if !in_child(
        "app_puts_the_command_line_above_the_variables",
        &[("ENVTOY_PR", "true"), ("ENVTOY_AFTER", "a1")],
    ) {
        return;
    }
    let seen = Rc::new(Cell::new(None));
    let observed = Rc::clone(&seen);
    let code = App::<Toy>::new("toy").run_from(
        ["toy", "prepare", "--no-pr", "--before", "b1"],
        move |toy| {
            observed.set(Some((pr(&toy), range(&toy) == (None, Some("b1")))));
            Ok(Done)
        },
    );
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(seen.get(), Some(((false, true), true)));
}

#[cfg(feature = "help")]
#[test]
fn help_names_each_variable() {
    if !in_child("help_names_each_variable", &[]) {
        return;
    }
    let prepare = Toy::command()
        .find_subcommand("prepare")
        .cloned()
        .expect("prepare");
    let text = help::document(prepare).render(RenderOptions::new(ColorMode::Never).width(200));
    let missing: Vec<_> = ["[env: ENVTOY_CONFIG]", "[env: ENVTOY_DRY_RUN]"]
        .into_iter()
        .filter(|needle| !text.contains(needle))
        .collect();
    assert!(missing.is_empty(), "missing {missing:?} in {text}");
}

#[expect(
    clippy::panic,
    clippy::rest_pattern_accessible_field,
    reason = "test extractor inspects one Cmd::Prepare field group at a time"
)]
fn bump(toy: &Toy) -> (bool, bool) {
    match &toy.command {
        Cmd::Prepare { bump, .. } => (bump.major, bump.minor),
        Cmd::Show { .. } => panic!("not prepare"),
    }
}

#[test]
fn a_flag_beats_the_variable_of_a_single_choice_group_member() {
    if !in_child(
        "a_flag_beats_the_variable_of_a_single_choice_group_member",
        &[("ENVTOY_MAJOR", "true")],
    ) {
        return;
    }
    assert_eq!(bump(&parse(&["prepare"])), (true, false));
    assert_eq!(bump(&parse(&["prepare", "--minor"])), (false, true));
}

#[test]
fn an_exclusive_flag_beats_every_variable() {
    if !in_child(
        "an_exclusive_flag_beats_every_variable",
        &[("ENVTOY_CONFIG", "ci/ver.yaml")],
    ) {
        return;
    }
    let Cmd::Show { config, list } = parse(&["show", "--list"]).command else {
        panic!("not show");
    };
    assert_eq!((config, list), (None, true));
}

#[cfg(feature = "app")]
mod env_usage {
    use ctl_core::prelude::*;

    use crate::common::child;

    #[derive(Parser)]
    #[command(
        name = "toy",
        version = "1.0.0",
        about = "toy",
        env_prefix = "ENVUSAGE"
    )]
    struct EnvUsageCli {
        #[arg(long, global = true, value_name = "PATH")]
        socket: Option<String>,
        #[command(flatten)]
        output: OutputArgs,
        #[command(subcommand)]
        command: EnvUsageCmd,
    }

    #[derive(Subcommand)]
    enum EnvUsageCmd {
        Run { name: String },
    }

    #[derive(serde::Serialize)]
    struct Done;

    impl Present for Done {
        fn present(&self) -> Document {
            Document::new()
        }
    }

    #[test]
    fn env_populated_global_option_is_omitted_from_parse_error_usage() {
        const SCOPE: child::Scope =
            child::Scope::new("CTL_CORE_ENV_USAGE_CHILD", "env_flags::env_usage");
        let Some(output) = child::in_child(
            SCOPE,
            "env_populated_global_option_is_omitted_from_parse_error_usage",
            &[("ENVUSAGE_SOCKET", "/tmp/daemon.sock")],
        ) else {
            let pretty_code = App::<EnvUsageCli>::new("toy")
                .view(|cli| cli.output.view())
                .run_from(["toy", "run"], |_cli| Ok(Done));
            assert_eq!(pretty_code, ExitCode::from(2));
            return;
        };
        let stderr = String::from_utf8_lossy(&output.stderr);
        #[cfg(feature = "error-context")]
        {
            let usage_lines: Vec<&str> = stderr
                .lines()
                .filter(|line| line.starts_with("Usage:"))
                .collect();
            assert_eq!(
                usage_lines,
                ["Usage: toy run [OPTIONS] <NAME>"],
                "expected canonical usage line without env-populated --socket: {stderr}"
            );
        }
        #[cfg(not(feature = "error-context"))]
        assert_eq!(
            stderr.trim(),
            "toy: one or more required arguments were not provided"
        );
    }

    #[test]
    #[expect(clippy::expect_used, reason = "test asserts valid JSON on stderr")]
    fn env_populated_global_option_is_omitted_from_json_parse_error_usage() {
        const SCOPE: child::Scope =
            child::Scope::new("CTL_CORE_ENV_USAGE_JSON_CHILD", "env_flags::env_usage");
        let Some(output) = child::in_child(
            SCOPE,
            "env_populated_global_option_is_omitted_from_json_parse_error_usage",
            &[("ENVUSAGE_SOCKET", "/tmp/daemon.sock")],
        ) else {
            let json_code = App::<EnvUsageCli>::new("toy")
                .view(|cli| cli.output.view())
                .run_from(["toy", "--json", "run"], |_cli| Ok(Done));
            assert_eq!(json_code, ExitCode::from(2));
            return;
        };
        let stderr = String::from_utf8_lossy(&output.stderr);
        let envelope: serde_json::Value =
            serde_json::from_str(&stderr).expect("valid JSON error envelope");
        assert_eq!(envelope["error"]["usage"], "toy run [OPTIONS] <NAME>");
        assert_eq!(
            envelope["error"]["parse"]["reason"],
            "missing_required_argument"
        );
    }
}
