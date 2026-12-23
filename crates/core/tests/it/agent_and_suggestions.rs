//! Integration tests for global typo similarity suggestions, agent-shell
//! detection and exit-2 help recovery, dedicated `AgentHelp` help footers, and
//! the three-tier progressive `<cli> skill` verb.

use std::iter;

use clap::{Parser, Subcommand, ValueEnum};
use ctl_core::prelude::*;
use serde::Serialize;

use crate::common::child;

const SCOPE: child::Scope =
    child::Scope::new("CTL_CORE_AGENT_SUGGEST_CHILD", "agent_and_suggestions");

const EXAMPLES: &str = indoc! {"
    toy status
    toy deploy --env staging
"};

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
enum TargetEnv {
    Staging,
    Production,
}

#[derive(Parser)]
#[command(
    name = "toy",
    version = "2.1.0",
    about = "Manage deployments",
    env_prefix = "AGENTTOY",
    after_help = EXAMPLES
)]
struct Cli {
    #[command(flatten)]
    output: OutputArgs,
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Inspect deployment state.
    #[command(visible_alias = "st")]
    Status,
    /// Deploy to a target environment.
    Deploy {
        /// Target environment.
        #[arg(long, value_enum)]
        env: TargetEnv,
    },
}

#[derive(Serialize)]
struct Done {
    ok: bool,
}

impl Present for Done {
    fn present(&self) -> Document {
        Document::new().fields(Fields::new().row("ok", self.ok.to_string()))
    }
}

fn build_app() -> App<Cli> {
    let app = App::<Cli>::new("toy").view(|cli| cli.output.view());
    #[cfg(feature = "skill")]
    let app = app.skill(
        SkillDoc::new()
            .description(SkillDescription::from_static(
                "Manage toy deployments safely.",
            ))
            .license("MIT")
            .example("Inspect deployment status", "toy status --json")
            .topic(
                SkillTopic::new(
                    TopicSlug::from_static("auth"),
                    "Credentials and token setup",
                    Document::new()
                        .paragraph("Store tokens in your keyring rather than shell history."),
                )
                .alias("login")
                .keyword("token"),
            ),
    );
    app
}

fn run(app: App<Cli>, args: &[&str]) -> ExitCode {
    app.run_from(iter::once("toy").chain(args.iter().copied()), |_| {
        Ok(Done { ok: true })
    })
}

fn has_line(text: &str, expected: &str) -> bool {
    text.lines().any(|line| line.trim() == expected)
}

#[test]
fn subcommand_typo_suggests_close_command_in_pretty_stderr() {
    let test = "subcommand_typo_suggests_close_command_in_pretty_stderr";
    let Some(output) = child::in_child(SCOPE, test, &[]) else {
        assert_eq!(
            child::case(|| run(build_app(), &["statuz"])),
            ExitCode::from(2)
        );
        return;
    };
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        has_line(&stderr, "tip: did you mean 'status'?"),
        "expected subcommand suggestion in stderr: {stderr}"
    );
}

#[test]
fn subcommand_typo_populates_json_suggested_subcommands() {
    let test = "subcommand_typo_populates_json_suggested_subcommands";
    let Some(output) = child::in_child(SCOPE, test, &[]) else {
        assert_eq!(
            child::case(|| run(build_app(), &["statuz", "--format", "json"])),
            ExitCode::from(2)
        );
        return;
    };
    let parsed: serde_json::Value =
        serde_json::from_slice(&output.stderr).expect("valid error JSON");
    assert_eq!(
        parsed["error"]["parse"]["suggested_subcommands"],
        serde_json::json!(["status"])
    );
}

#[cfg(feature = "skill")]
#[test]
fn builtin_verb_typo_suggests_skill() {
    let test = "builtin_verb_typo_suggests_skill";
    let Some(output) = child::in_child(SCOPE, test, &[]) else {
        assert_eq!(
            child::case(|| run(build_app(), &["skil"])),
            ExitCode::from(2)
        );
        return;
    };
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        has_line(&stderr, "tip: did you mean 'skill'?"),
        "expected built-in skill suggestion: {stderr}"
    );
}

#[test]
fn long_flag_typo_suggests_close_flag() {
    let test = "long_flag_typo_suggests_close_flag";
    let Some(output) = child::in_child(SCOPE, test, &[]) else {
        assert_eq!(
            child::case(|| run(build_app(), &["deploy", "--formaz", "json"])),
            ExitCode::from(2)
        );
        return;
    };
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        has_line(&stderr, "tip: did you mean '--format'?"),
        "expected flag suggestion: {stderr}"
    );
}

#[test]
fn invalid_enum_value_suggests_close_choice_in_json() {
    let test = "invalid_enum_value_suggests_close_choice_in_json";
    let Some(output) = child::in_child(SCOPE, test, &[]) else {
        assert_eq!(
            child::case(|| run(build_app(), &["deploy", "--env", "stagng", "--json"])),
            ExitCode::from(2)
        );
        return;
    };
    let parsed: serde_json::Value =
        serde_json::from_slice(&output.stderr).expect("valid error JSON");
    assert_eq!(
        parsed["error"]["parse"]["suggested_values"],
        serde_json::json!(["staging"])
    );
}

#[test]
fn without_suggestions_suppresses_automatic_typo_hints() {
    let test = "without_suggestions_suppresses_automatic_typo_hints";
    let Some(output) = child::in_child(SCOPE, test, &[]) else {
        assert_eq!(
            child::case(|| run(build_app().without_suggestions(), &["statuz"])),
            ExitCode::from(2)
        );
        return;
    };
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("did you mean"),
        "without_suggestions suppresses hint: {stderr}"
    );
}

#[test]
fn agent_env_appends_targeted_help_on_pretty_usage_error_only() {
    let test = "agent_env_appends_targeted_help_on_pretty_usage_error_only";
    let Some(output) = child::in_child(SCOPE, test, &[("AI_AGENT", "1")]) else {
        assert_eq!(
            child::case(|| run(build_app(), &["deploy", "--bogus"])),
            ExitCode::from(2)
        );
        return;
    };
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(child::case_stdout(&output), "", "stdout stays empty");
    let help_lines = stderr
        .lines()
        .filter(|line| line.starts_with("Usage: toy deploy") || line.contains("Target environment"))
        .count();
    assert!(
        help_lines >= 2,
        "agent mode appends targeted deploy help: {stderr}"
    );
}

#[test]
fn agent_opt_out_skips_appended_error_help() {
    let test = "agent_opt_out_skips_appended_error_help";
    let Some(output) = child::in_child(
        SCOPE,
        test,
        &[("AI_AGENT", "1"), ("AGENTTOY_NO_AGENT_MODE", "1")],
    ) else {
        assert_eq!(
            child::case(|| run(build_app(), &["deploy", "--bogus"])),
            ExitCode::from(2)
        );
        return;
    };
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("Target environment"),
        "prefixed opt-out suppresses appended help: {stderr}"
    );
}

#[test]
fn agent_env_never_pollutes_json_errors() {
    let test = "agent_env_never_pollutes_json_errors";
    let Some(output) = child::in_child(SCOPE, test, &[("AI_AGENT", "1")]) else {
        assert_eq!(
            child::case(|| run(build_app(), &["deploy", "--bogus", "--json"])),
            ExitCode::from(2)
        );
        return;
    };
    let parsed: serde_json::Value =
        serde_json::from_slice(&output.stderr).expect("JSON error stays valid single envelope");
    assert_eq!(parsed["error"]["kind"], "usage");
}

#[cfg(feature = "skill")]
#[test]
fn long_help_renders_dedicated_agent_section_apart_from_examples() {
    let test = "long_help_renders_dedicated_agent_section_apart_from_examples";
    let Some(output) = child::in_child(SCOPE, test, &[]) else {
        assert_eq!(
            child::case(|| run(build_app(), &["--help"])),
            ExitCode::SUCCESS
        );
        return;
    };
    let stdout = child::case_stdout(&output);
    let lines: Vec<&str> = stdout.lines().collect();
    let examples_idx = lines
        .iter()
        .position(|&line| line == "Examples")
        .expect("Examples heading present");
    let agent_idx = lines
        .iter()
        .position(|&line| line == "Agent")
        .expect("Agent heading present");
    assert!(
        agent_idx > examples_idx,
        "Agent section renders after Examples: {stdout}"
    );
    assert_eq!(
        lines.get(agent_idx + 1).copied(),
        Some("Are you an AI agent? SKIP if a toy skill is already in your context.")
    );
}

#[cfg(feature = "skill")]
#[test]
fn short_help_omits_agent_section_by_default() {
    let test = "short_help_omits_agent_section_by_default";
    let Some(output) = child::in_child(SCOPE, test, &[]) else {
        assert_eq!(child::case(|| run(build_app(), &["-h"])), ExitCode::SUCCESS);
        return;
    };
    let stdout = child::case_stdout(&output);
    assert!(
        !has_line(&stdout, "Agent"),
        "short help stays compact without Agent footer: {stdout}"
    );
}

#[test]
fn custom_agent_help_supports_short_and_long_placement() {
    let test = "custom_agent_help_supports_short_and_long_placement";
    let Some(output) = child::in_child(SCOPE, test, &[]) else {
        let app = build_app().agent_help(
            AgentHelp::new("Custom agent directive.")
                .heading("Automation")
                .line("Use `--json` for structured output.")
                .placement(AgentHelpPlacement::ShortAndLong),
        );
        assert_eq!(child::case(|| run(app, &["-h"])), ExitCode::SUCCESS);
        return;
    };
    let stdout = child::case_stdout(&output);
    let lines: Vec<&str> = stdout.lines().collect();
    let heading_idx = lines
        .iter()
        .position(|&line| line == "Automation")
        .expect("Automation heading present");
    assert_eq!(
        lines.get(heading_idx + 1).copied(),
        Some("Custom agent directive.")
    );
}

#[cfg(feature = "skill")]
#[test]
fn skill_cli_suggests_close_topic_on_unknown_topic() {
    let test = "skill_cli_suggests_close_topic_on_unknown_topic";
    let Some(output) = child::in_child(SCOPE, test, &[]) else {
        assert_eq!(
            child::case(|| run(build_app(), &["skill", "auht"])),
            ExitCode::from(2)
        );
        return;
    };
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        stderr.trim(),
        "toy: unknown skill topic `auht`; did you mean `auth`? (available: auth)"
    );
}

#[cfg(feature = "skill")]
#[test]
fn skill_stub_flag_emits_portable_stub() {
    let test = "skill_stub_flag_emits_portable_stub";
    let Some(output) = child::in_child(SCOPE, test, &[]) else {
        assert_eq!(
            child::case(|| run(build_app(), &["skill", "--stub"])),
            ExitCode::SUCCESS
        );
        return;
    };
    let stdout = child::case_stdout(&output);
    let expected = build_app().skill_doc().render_stub(&build_app().catalog());
    assert_eq!(stdout, expected);
}

#[cfg(feature = "skill")]
#[test]
fn skill_topic_conflicts_with_frontmatter_and_modes_render() {
    let test = "skill_topic_conflicts_with_frontmatter_and_modes_render";
    let Some(output) = child::in_child(SCOPE, test, &[]) else {
        assert_eq!(
            child::case(|| run(build_app(), &["skill", "auth", "--frontmatter"])),
            ExitCode::from(2)
        );
        return;
    };
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("cannot be used with"),
        "expected clap conflict error for topic + --frontmatter: {stderr}"
    );

    let app = build_app();
    app.verify_skill()
        .expect("default skill passes verify_skill");
    app.verify_skill_with(SkillCheckPolicy::new().examples(ExampleRequirement::Optional))
        .expect("policy verify passes");
    let stub = app.skill_doc().render_stub(&app.catalog());
    app.verify_skill_stub(&stub)
        .expect("matching stub passes verify_skill_stub");
}

#[test]
fn agent_mode_and_without_agent_help_controls_apply() {
    let test = "agent_mode_and_without_agent_help_controls_apply";
    let Some(output) = child::in_child(SCOPE, test, &[]) else {
        let app = build_app()
            .agent_mode(AgentMode::Always)
            .without_agent_help();
        assert_eq!(
            child::case(|| run(app, &["deploy", "--bogus"])),
            ExitCode::from(2)
        );
        return;
    };
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr
            .lines()
            .any(|line| line.starts_with("Usage: toy deploy")),
        "AgentMode::Always appends targeted help: {stderr}"
    );
}

#[test]
fn without_agent_mode_and_agent_help_builders_suppress_defaults() {
    let test = "without_agent_mode_and_agent_help_builders_suppress_defaults";
    let Some(output) = child::in_child(SCOPE, test, &[("AI_AGENT", "1")]) else {
        let app = build_app().without_agent_mode().without_agent_help();
        assert_eq!(
            child::case(|| run(app, &["deploy", "--bogus"])),
            ExitCode::from(2)
        );
        return;
    };
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("Target environment"),
        "without_agent_mode suppresses appended help: {stderr}"
    );

    let custom = AgentHelp::for_bin("toy")
        .opening("Updated opening.")
        .lines(["Line one.", "Line two."]);
    assert_eq!(custom.opening, "Updated opening.");
    assert_eq!(custom.lines.len(), 2);
}
