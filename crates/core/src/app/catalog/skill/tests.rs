use clap::{Parser, Subcommand, ValueEnum};
use indoc::indoc;
use rstest::rstest;

use super::{
    BudgetFormula, ExampleRequirement, SkillBudget, SkillCheckPolicy, SkillDescription, SkillDoc,
    SkillName, SkillTopic,
};
use crate::catalog::CommandCatalog;

#[derive(Clone, Copy, ValueEnum)]
enum Mode {
    Fast,
    Full,
}

#[derive(Parser)]
#[command(name = "toy", version = "1.2.3", about = "Manage toy tasks")]
struct ToyCli {
    #[command(subcommand)]
    command: ToyCommand,
}

#[derive(Subcommand)]
enum ToyCommand {
    /// Inspect status.
    #[command(visible_alias = "st")]
    Status {
        /// Run mode.
        #[arg(long, value_enum, default_value_t = Mode::Fast)]
        mode: Mode,
    },
    /// Add one task.
    Add {
        /// Task title.
        #[arg(long)]
        title: String,
    },
}

#[rstest]
#[case::valid("toy-cli", true)]
#[case::digits("v2-tool", true)]
#[case::empty("", false)]
#[case::uppercase("Toy", false)]
#[case::leading_dash("-toy", false)]
#[case::trailing_dash("toy-", false)]
#[case::double_dash("toy--cli", false)]
#[case::underscore("toy_cli", false)]
fn skill_name_enforces_agentskills_slug_rules(#[case] raw: &str, #[case] valid: bool) {
    assert_eq!(SkillName::parse(raw).is_ok(), valid, "input `{raw}`");
}

#[test]
fn skill_description_rejects_blank_and_overlong() {
    let blank = SkillDescription::parse("   ").expect_err("blank description fails");
    assert_eq!(blank.field(), "description");
    let overlong =
        SkillDescription::parse("a".repeat(1025)).expect_err("overlong description fails");
    assert_eq!(overlong.field(), "description");
    assert_eq!(
        SkillDescription::parse("  Concise summary.  ")
            .expect("valid description")
            .as_str(),
        "Concise summary."
    );
}

#[test]
fn stub_carries_independent_stub_version_and_omits_binary_version() {
    let mut first = CommandCatalog::for_cli::<ToyCli>("toy");
    first.version = Some("1.2.3".to_owned());
    let mut second = first.clone();
    second.version = Some("9.9.9".to_owned());

    let doc = SkillDoc::new()
        .license("MIT")
        .allowed_tool("Bash(toy:*)")
        .stub_version("2")
        .reference("references/bootstrap.md", "Offline install")
        .topic(SkillTopic::new(
            "modes",
            "Execution modes",
            "Use `--mode full` for complete runs.",
        ));

    let stub_a = doc.render_stub(&first);
    let stub_b = doc.render_stub(&second);
    assert_eq!(stub_a, stub_b, "stub is invariant across binary releases");
    insta::assert_snapshot!("skill_stub_tier1", stub_a);
}

#[test]
fn guide_uses_compact_commands_and_versioned_sentinel_and_passes_check() {
    let catalog = CommandCatalog::for_cli::<ToyCli>("toy");
    let doc = SkillDoc::new()
        .description("Manage toy tasks from the terminal.")
        .section(
            "Quick start",
            indoc! {"
                ```sh
                toy status --mode fast
                ```
            "},
        )
        .commands_slot()
        .topic(
            SkillTopic::new("modes", "Execution modes", "Choose `fast` or `full`.")
                .alias("run-modes")
                .keyword("performance"),
        );

    doc.check(&catalog).expect("valid skill doc passes check");
    let stub = doc.render_stub(&catalog);
    doc.check_stub(&catalog, &stub)
        .expect("matching stub passes check_stub");

    let guide = doc.render_guide(&catalog);
    insta::assert_snapshot!("skill_guide_tier2", guide);

    let full = doc.render_full(&catalog);
    let headings: Vec<&str> = full
        .lines()
        .filter(|line| line.starts_with("## "))
        .collect();
    assert_eq!(
        headings,
        vec![
            "## Quick start",
            "## Commands",
            "## Inputs",
            "## Topics",
            "## Topic: modes",
        ]
    );

    let topic = doc
        .render_topic(&catalog, "run-modes")
        .expect("alias resolves topic");
    insta::assert_snapshot!("skill_topic_tier3", topic);
    assert_eq!(doc.suggest_topics("performnce"), vec!["modes"]);
}

#[test]
fn check_catches_budget_examples_and_stub_drift() {
    let catalog = CommandCatalog::for_cli::<ToyCli>("toy");
    let tight = SkillDoc::new().max_lines(5);
    let err = tight
        .check(&catalog)
        .expect_err("fails examples and budget");
    let checks: Vec<&str> = err.violations().iter().map(|v| v.check).collect();
    assert_eq!(checks, vec!["examples", "budget"]);

    let scaled = BudgetFormula::new().limit_for(&catalog, 1);
    assert!((100..=320).contains(&scaled), "scaled limit: {scaled}");

    let relaxed = SkillDoc::new().budget(SkillBudget::Unlimited);
    relaxed
        .check_with(
            &catalog,
            SkillCheckPolicy::new().examples(ExampleRequirement::Optional),
        )
        .expect("relaxed policy passes");
    let drift = relaxed
        .check_stub_with(
            &catalog,
            "stale stub",
            SkillCheckPolicy::new().examples(ExampleRequirement::Optional),
        )
        .expect_err("stale stub fails");
    assert_eq!(drift.violations()[0].check, "stub_drift");
}
