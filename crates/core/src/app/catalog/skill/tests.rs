use std::collections::BTreeSet;

use clap::{Parser, Subcommand, ValueEnum};
use rstest::rstest;

use super::{
    BudgetFormula, ExampleRequirement, SkillBudget, SkillCheckPolicy, SkillDescription, SkillDoc,
    SkillName, SkillTopic, StubConfig, TopicSlug, assert_unique_topic_names,
    assert_valid_compatibility,
};
use crate::{
    catalog::{CommandCatalog, CommandExample, ErrorKindDoc, ExamplesLayout, examples_section},
    document::{Block, Document, Section, Text, doc},
    format::MarkdownOptions,
};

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
    assert_eq!(TopicSlug::parse(raw).is_ok(), valid, "slug `{raw}`");
}

#[test]
fn const_static_constructors_validate_at_compile_time() {
    const NAME: SkillName = SkillName::from_static("toy-cli");
    const SLUG: TopicSlug = TopicSlug::from_static("modes");
    const DESC: SkillDescription = SkillDescription::from_static("Manage toy tasks.");

    assert_eq!(NAME.as_str(), "toy-cli");
    assert_eq!(SLUG.as_str(), "modes");
    assert_eq!(DESC.as_str(), "Manage toy tasks.");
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
fn stub_is_invariant_across_binary_versions_and_supports_custom_metadata() {
    let mut first = CommandCatalog::for_cli::<ToyCli>("toy");
    first.version = Some("1.2.3".to_owned());
    let mut second = first.clone();
    second.version = Some("9.9.9".to_owned());

    let doc = SkillDoc::new()
        .license("MIT")
        .allowed_tool("Bash(toy:*)")
        .reference("references/bootstrap.md", "Offline install")
        .topic(SkillTopic::new(
            TopicSlug::from_static("modes"),
            "Execution modes",
            doc! {
                p { "Use " code { "--mode full" } " for complete runs." }
            },
        ));

    let stub_a = doc.render_stub(&first);
    let stub_b = doc.render_stub(&second);
    assert_eq!(stub_a, stub_b, "stub is invariant across binary releases");
    insta::assert_snapshot!("skill_stub_tier1", stub_a);
}

#[test]
fn stub_and_guide_omit_duplicate_frontmatter_description_by_default() {
    const DESCRIPTION: &str = "Unique trigger description for toy tasks.";

    let catalog = CommandCatalog::for_cli::<ToyCli>("toy");
    let doc = crate::skill! {
        description: SkillDescription::from_static(DESCRIPTION),
        section("Quick start") {
            code_block("sh") { "toy status" }
        }
    };

    assert_eq!(doc.render_stub(&catalog).matches(DESCRIPTION).count(), 1);
    assert_eq!(doc.render_guide(&catalog).matches(DESCRIPTION).count(), 0);
    assert_eq!(doc.render_full(&catalog).matches(DESCRIPTION).count(), 0);
    assert_eq!(
        doc.render_guide_with_frontmatter(&catalog)
            .matches(DESCRIPTION)
            .count(),
        1
    );
    assert_eq!(
        doc.render_full_with_frontmatter(&catalog)
            .matches(DESCRIPTION)
            .count(),
        1
    );

    let custom_intro = "Explicit non-redundant stub note.";
    let custom_stub = doc.stub_intro(custom_intro).render_stub(&catalog);
    assert_eq!(custom_stub.matches(DESCRIPTION).count(), 1);
    assert_eq!(custom_stub.matches(custom_intro).count(), 1);
}

#[test]
fn stub_config_allows_overriding_and_clearing_defaults() {
    let catalog = CommandCatalog::for_cli::<ToyCli>("toy");
    let custom = SkillDoc::from_catalog().metadata("owner", "ops").stub(
        StubConfig::new()
            .intro("Custom stub intro.")
            .guidance(doc! { p { "Custom guidance only." } })
            .without_discovery()
            .max_lines(Some(20)),
    );
    let stub = custom.render_stub(&catalog);
    insta::assert_snapshot!("skill_stub_custom_overrides", stub);
}

#[test]
fn guide_uses_compact_commands_and_versioned_sentinel_and_passes_check() {
    let catalog = CommandCatalog::for_cli::<ToyCli>("toy");
    let doc = crate::skill! {
        description: "Manage toy tasks from the terminal.",
        section("Quick start") {
            code_block("sh") { "toy status --mode fast" }
        }
        commands_slot;
        topic("modes") {
            summary: "Execution modes",
            aliases: ["run-modes"],
            keywords: ["performance"],
            p { "Choose " code("fast") " or " code("full") "." }
        }
    };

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
            "## Topics",
            "## Topic: modes",
        ]
    );
    assert!(full.contains("### Inputs"), "{full}");

    let topic = doc
        .render_topic(&catalog, "run-modes")
        .expect("alias resolves topic");
    insta::assert_snapshot!("skill_topic_tier3", topic);
    assert_eq!(doc.suggest_topics("performnce"), vec!["modes"]);
}

#[test]
fn check_catches_budget_stub_budget_examples_and_stub_drift() {
    let catalog = CommandCatalog::for_cli::<ToyCli>("toy");
    let tight = SkillDoc::new()
        .stub(StubConfig::new().max_lines(Some(3)))
        .max_lines(5);
    let err = tight
        .check(&catalog)
        .expect_err("fails examples, stub_budget, and budget");
    let checks: Vec<&str> = err.violations().iter().map(|v| v.check).collect();
    assert_eq!(checks, vec!["examples", "stub_budget", "budget"]);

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
    assert!(
        drift
            .to_string()
            .starts_with("skill contract failed with 1 violation(s):")
    );
}

#[test]
fn frontmatter_accessors_and_contract_violations_are_reported() {
    let valid_name = SkillName::parse("my-cli").expect("valid name");
    assert_eq!(valid_name.as_str(), "my-cli");
    assert_eq!(valid_name.as_ref(), "my-cli");
    assert_eq!(valid_name.to_string(), "my-cli");

    let overlong_name = SkillName::parse("a".repeat(65)).expect_err("overlong name fails");
    assert_eq!(overlong_name.field(), "name");
    assert_eq!(overlong_name.reason(), "length 65 exceeds maximum 64");
    assert_eq!(
        overlong_name.to_string(),
        "invalid skill name: length 65 exceeds maximum 64"
    );

    let valid_desc = SkillDescription::parse("Manage tasks.").expect("valid desc");
    assert_eq!(valid_desc.as_ref(), "Manage tasks.");
    assert_eq!(valid_desc.to_string(), "Manage tasks.");

    let catalog = CommandCatalog::for_cli::<ToyCli>("toy");
    let invalid = SkillDoc::default()
        .name(valid_name)
        .description(valid_desc)
        .license("   ")
        .compatibility("x".repeat(501))
        .metadata("", "val")
        .metadata("key", "  ")
        .allowed_tool("   ")
        .section("", Document::new())
        .reference("", "")
        .topic(SkillTopic::new(
            TopicSlug::from_static("empty"),
            "",
            Document::new(),
        ))
        .topic(SkillTopic::new(
            TopicSlug::from_static("modes"),
            "Mode summary",
            Document::new().paragraph("Mode body"),
        ))
        .topic(
            SkillTopic::new(
                TopicSlug::from_static("modes"),
                "Dup summary",
                Document::new().paragraph("Dup body"),
            )
            .alias("other"),
        )
        .topic(
            SkillTopic::new(
                TopicSlug::from_static("other"),
                "Other",
                Document::new().paragraph("Body"),
            )
            .alias("modes"),
        );

    let err = invalid.check(&catalog).expect_err("invalid doc fails");
    let unique_checks: BTreeSet<&str> = err.violations().iter().map(|v| v.check).collect();
    assert_eq!(
        unique_checks,
        BTreeSet::from(["examples", "frontmatter", "reference", "section", "topic",])
    );
    assert!(err.violations()[0].to_string().starts_with('['));

    let blank_compat = SkillDoc::new()
        .compatibility("   ")
        .example("Run status", "toy status")
        .check(&catalog)
        .expect_err("blank compatibility fails");
    assert_eq!(blank_compat.violations()[0].check, "frontmatter");
}

#[derive(Parser)]
#[command(name = "toy", version = "1.2.3", about = "Manage toy tasks")]
struct RichCli {
    /// Output format.
    #[arg(long, global = true, env = "TOY_FORMAT")]
    format: Option<String>,
    /// Structured input path.
    #[arg(long, global = true, env = "TOY_INPUT")]
    input: Option<String>,
    #[command(subcommand)]
    command: ToyCommand,
}

#[test]
fn render_options_slots_omissions_sentinels_and_budget_formula_work() {
    let mut catalog = CommandCatalog::for_cli::<RichCli>("toy");
    if let Some(first) = catalog.commands.first_mut() {
        first
            .errors
            .push(ErrorKindDoc::new("not_found", 1, "Target | missing"));
        first
            .examples
            .push(CommandExample::new("Check status", "toy status"));
    }

    let doc = SkillDoc::new()
        .description(SkillDescription::from_static(r#"Quote "and" \slash"#))
        .compatibility("Requires Unix")
        .metadata("owner", "team")
        .stub_intro("Custom intro line.")
        .commands_slot()
        .examples_slot()
        .environment_slot()
        .errors_slot()
        .topics_slot()
        .sentinel("[custom:end]")
        .without_line_budget()
        .topic(SkillTopic::new(
            TopicSlug::from_static("env"),
            "Environment guide",
            Document::new().paragraph("Set env vars."),
        ));

    doc.check(&catalog).expect("rich doc passes check");
    let guide_fm = doc.render_guide_with_frontmatter(&catalog);
    assert!(guide_fm.starts_with("---"));
    assert_eq!(guide_fm.lines().last(), Some("[custom:end]"));

    let full_fm = doc.render_full_with_frontmatter(&catalog);
    assert!(full_fm.starts_with("---"));
    assert_eq!(full_fm.lines().last(), Some("[custom:end]"));

    let topics_idx = doc.render_topics_index(&catalog);
    assert!(topics_idx.lines().any(|line| line.starts_with("| `env` |")));

    let empty_topics_idx = SkillDoc::new().render_topics_index(&catalog);
    assert!(
        empty_topics_idx
            .lines()
            .any(|line| line == "No deep-dive topics are registered.")
    );

    let omitted = SkillDoc::new()
        .omit_commands()
        .omit_examples()
        .omit_environment()
        .omit_errors()
        .omit_topics()
        .without_sentinel();
    let minimal_guide = omitted.render_guide(&catalog);
    assert!(!minimal_guide.lines().any(|line| line.starts_with("## ")));
    assert!(
        !omitted
            .render_stub(&catalog)
            .lines()
            .any(|line| line.starts_with("Confirm that output ends with"))
    );
    assert!(omitted.render_topic(&catalog, "missing").is_none());

    let formula = BudgetFormula::default()
        .base_lines(50)
        .min_lines(60)
        .max_lines(200);
    let computed = SkillBudget::Scaled(formula).limit_for(&catalog, 2);
    assert!(computed.is_some_and(|n| (60..=200).contains(&n)));

    let custom_stub = StubConfig::default()
        .guidance_heading("Start here")
        .without_guidance()
        .discovery_heading("More help")
        .discovery_entries(["Run `toy --help`."])
        .max_lines(Some(30));
    assert_eq!(custom_stub.line_limit(), Some(30));
    let rendered_custom = SkillDoc::new()
        .metadata("trailing", "Usage:")
        .metadata("sci", "1e3")
        .metadata("hex", "0x1F")
        .metadata("inf", ".inf")
        .metadata("signed", "+1")
        .stub(custom_stub)
        .render_stub(&catalog);
    insta::assert_snapshot!("skill_stub_yaml_quoting", rendered_custom);
}

#[test]
fn skill_and_topic_macros_and_typestate_builders_cover_full_dsl() {
    let catalog = CommandCatalog::for_cli::<ToyCli>("toy");

    let external_topic = crate::topic! {
        slug: "projections",
        summary: "Built-in projection presets",
        aliases: ["presets"],
        keywords: ["env", "paths"],
        table(code) {
            head { "Preset", "Env" }
            row { "nu", "NU_LIB_DIRS" }
        }
    };

    let workflows = [
        ("Inspect status", "toy status --mode fast"),
        ("Check full status", "toy status --mode full"),
    ];

    let doc = crate::skill! {
        name: "toy",
        description: from_catalog,
        license: "MIT",
        compatibility: "Requires toy on PATH",
        allowed_tools: ["Bash(toy:*)"],
        metadata {
            "owner" => "vsh",
        }
        stub_intro: "Toy CLI guide.",
        references {
            "references/setup.md" => "Setup notes",
        }
        section("Workflows") {
            ul {
                @for ((label, cmd) in workflows) {
                    li { (label) ": " code(cmd) }
                }
            }
        }
        commands_slot;
        examples_slot;
        topics_slot;
        examples {
            @for ((label, cmd) in workflows) {
                label => cmd,
            }
        }
        topic("modes") {
            summary: "Execution modes",
            p { "Choose " code(["fast", "full"]) "." }
        }
        topics [external_topic]
    };

    doc.check(&catalog).expect("macro-built skill passes check");
    assert_eq!(doc.topics().len(), 2);
    assert!(doc.find_topic("presets").is_some());

    let built = SkillDoc::builder()
        .description_from_catalog()
        .license("MIT")
        .build()
        .allowed_tools(["Bash(toy:*)"])
        .block(Block::Paragraph(Text::plain("Extra block.")))
        .examples([("Run status", "toy status")])
        .extend_topics([crate::topic! {
            slug: "extra",
            summary: "Extra topic",
            p { "Extra body." }
        }]);
    built
        .check(&catalog)
        .expect("typestate builder doc passes check");

    const {
        assert_valid_compatibility("Requires Unix");
        assert_unique_topic_names(&["modes", "projections"]);
    }
}

#[test]
fn examples_layout_auto_table_sections_script_and_aligned_tables_snapshot_cleanly() {
    let catalog = CommandCatalog::for_cli::<ToyCli>("toy");

    let auto_table = crate::skill! {
        description: "Manage toy tasks.",
        omit_commands;
        omit_environment;
        omit_errors;
        omit_topics;
        examples {
            { "Check " code("toy") " status in fast mode" } => "toy status --mode fast",
            "Add one task" => r#"toy add --title "ship""#,
        }
    };
    insta::assert_snapshot!(
        "skill_examples_auto_table",
        auto_table.render_guide(&catalog)
    );

    let auto_mixed = crate::skill! {
        description: "Manage toy tasks.",
        omit_commands;
        omit_environment;
        omit_errors;
        omit_topics;
        examples {
            { "Check " code("toy") " status in fast mode" } => "toy status --mode fast",
            { "Pipe " code("status") " through " code("jq") } => code_block("sh") {
                "
                toy status --mode full --json \\
                  | jq '.status'
                "
            },
            "Add one task after checking" => r#"toy add --title "ship""#,
        }
    };
    insta::assert_snapshot!(
        "skill_examples_auto_mixed_sections",
        auto_mixed.render_guide(&catalog)
    );

    let script_layout = auto_table
        .examples_layout(ExamplesLayout::Script)
        .without_sentinel();
    insta::assert_snapshot!(
        "skill_examples_script_layout",
        script_layout.render_guide(&catalog)
    );

    let aligned = crate::skill! {
        description: "Manage toy tasks.",
        align_tables;
        examples {
            { "Check " code("toy") " status" } => "toy status --mode fast",
        }
        topic("modes") {
            summary: "Execution modes",
            table {
                head { code("Mode"), numeric("Cost"), "Summary" }
                row { "fast", "1", "Quick pass" }
                row { "full", "10", "Exhaustive pass" }
            }
        }
    };
    assert_eq!(
        aligned.markdown_options(),
        MarkdownOptions::new().aligned_tables()
    );
    insta::assert_snapshot!("skill_aligned_tables_guide", aligned.render_guide(&catalog));
    insta::assert_snapshot!(
        "skill_aligned_tables_topic",
        aligned
            .render_topic(&catalog, "modes")
            .expect("modes topic exists")
    );

    let deep = Document::new().section(Section::new(
        "L1",
        Section::new(
            "L2",
            Section::new(
                "L3",
                Section::new(
                    "L4",
                    Section::new(
                        "L5",
                        examples_section(
                            &[&CommandExample::new(
                                crate::text! { "Deep " code("h6") " example" },
                                "toy status",
                            )],
                            ExamplesLayout::Sections,
                        )
                        .expect("non-empty examples section"),
                    ),
                ),
            ),
        ),
    ));
    insta::assert_snapshot!("examples_nested_h6_clamp", deep.to_markdown());
}
