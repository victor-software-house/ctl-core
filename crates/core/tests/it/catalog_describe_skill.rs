//! Single-source `CommandCatalog`, built-in `describe`, `skill`,
//! `App::command_metas`, `--help` examples projection, `--usage-spec`
//! visibility alignment, and composable surface snapshot tests.
use std::collections::BTreeSet;
use std::iter;

use clap::{ArgAction, ValueEnum};
use ctl_core::catalog::{
    ArgumentRequirement, ArgumentScope, CatalogReport, CommandExample, CommandHints, CommandMeta,
    ErrorKindDoc, Exposure,
};
use ctl_core::format::{JSON, PRETTY};
use ctl_core::prelude::*;
use ctl_fixture::{SurfaceRunner, surface_snapshot_tests};
use rstest::rstest;
use serde::Serialize;
use serde_json::json;

use crate::common::child;

const SCOPE: child::Scope =
    child::Scope::new("CTL_CORE_CATALOG_SKILL_CHILD", "catalog_describe_skill");

#[derive(Clone, Copy, ValueEnum)]
enum Priority {
    Low,
    Normal,
    High,
}

#[derive(Parser)]
#[command(name = "toy", version = "1.2.3", about = "Manage tasks")]
struct ToyCli {
    #[command(flatten)]
    output: OutputArgs,
    #[command(subcommand)]
    command: ToyCommand,
}

#[derive(Subcommand)]
enum ToyCommand {
    /// Show queue summary.
    Status,
    /// Manage queue entries.
    Queue {
        #[command(subcommand)]
        action: QueueCommand,
    },
    /// Hidden debug command.
    #[command(hide = true)]
    Debug,
    /// Generate shell completion script.
    Completion,
    /// Internal sync command hidden from usage-spec via `CommandMeta`.
    Internal,
}

#[derive(Subcommand)]
enum QueueCommand {
    /// Add a task to the queue.
    #[command(visible_alias = "new")]
    Add {
        /// Task title.
        #[arg(long)]
        title: String,
        /// Priority level.
        #[arg(long, value_enum, default_value_t = Priority::Normal)]
        priority: Priority,
    },
    /// List queued tasks.
    List,
}

#[derive(Serialize)]
struct OkPayload {
    ok: bool,
}

impl Present for OkPayload {
    fn present(&self) -> Document {
        Document::new().fields(Fields::new().row("ok", self.ok.to_string()))
    }
}

fn toy_metas() -> Vec<CommandMeta> {
    vec![
        CommandMeta::new(["status"])
            .hints(CommandHints::new().read_only().idempotent())
            .as_resource(),
        CommandMeta::new(["queue", "add"])
            .hints(CommandHints::new())
            .output_schema(json!({
                "type": "object",
                "properties": { "ok": { "type": "boolean" } },
                "required": ["ok"],
            }))
            .error(ErrorKindDoc::new("conflict", 3, "Duplicate task title"))
            .example(
                CommandExample::new(
                    text! { "Add a task via " code("queue add") },
                    "toy queue add --title ship",
                )
                .input_json(json!({ "title": "ship" })),
            ),
        CommandMeta::new(["internal"]).expose(Exposure::all().hide_from_usage_spec()),
    ]
}

fn toy_skill() -> SkillDoc {
    skill! {
        description: "Manage repository tasks deterministically.",
        section("Triggers") {
            ul {
                li { "Use when managing repository tasks." }
            }
        }
        section("Constraints") {
            ul {
                li { "Never pass secrets on the command line." }
            }
        }
        section("Workflows") {
            ul {
                li { "Run " code("toy status") " before mutating the queue." }
            }
        }
        examples {
            { "Inspect current " code("toy") " queue status" } => "toy status --json",
        }
        topic("queue") {
            summary: "Queue workflows and priority levels",
            aliases: ["tasks"],
            keywords: ["priority"],
            p { "Use " code("toy queue add --title <TITLE>") " to append tasks." }
        }
    }
}

fn configured_app() -> App<ToyCli> {
    App::<ToyCli>::new("toy")
        .view(|cli| cli.output.view())
        .command_metas(toy_metas())
        .skill(toy_skill())
}

fn surface_app() -> App<ToyCli> {
    let app = configured_app().fallback_width(Some(80));
    #[cfg(feature = "input-document")]
    let app = app.without_input();
    app
}

fn render_surface_in_process(argv: &[String]) -> String {
    let app = surface_app();
    let catalog = app.catalog();
    let doc = app.skill_doc();
    let borrowed: Vec<&str> = argv.iter().map(String::as_str).collect();
    match borrowed.as_slice() {
        ["skill", "--stub"] => doc.render_stub(&catalog),
        ["skill"] => doc.render_guide(&catalog),
        ["skill", "--frontmatter"] => doc.render_guide_with_frontmatter(&catalog),
        ["skill", "--full"] => doc.render_full(&catalog),
        ["skill", "--topics"] => doc.render_topics_index(&catalog),
        ["skill", topic] => {
            let rendered = doc.render_topic(&catalog, topic);
            assert!(rendered.is_some(), "unknown topic `{topic}`");
            rendered.unwrap_or_default()
        }
        ["describe", "--format", "json"] => {
            let captured = View::new(&JSON, ColorMode::Never)
                .capture(&CatalogReport::Catalog(catalog.for_describe()));
            assert!(captured.is_ok(), "capture describe JSON: {captured:?}");
            captured.map_or_default(|out| out.text().to_owned())
        }
        other => {
            assert!(
                other.is_empty(),
                "unexpected surface argv in test runner: {other:?}"
            );
            String::new()
        }
    }
}

surface_snapshot_tests! {
    app: surface_app(),
    runner: SurfaceRunner::builder()
        .in_process(render_surface_in_process)
        .redact_version("1.2.3")
        .build(),
    crawl: SurfaceCrawl::builder()
        .without_root_help()
        .without_subcommand_help()
        .build(),
    snapshot_dir: "snapshots/surface",
}

#[test]
fn surface_crawl_discovers_help_skill_describe_and_honors_exclusions() {
    let app = surface_app();
    let full = app.surface_cases(&SurfaceCrawl::all());
    let names: Vec<&str> = full.iter().map(|case| case.name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "help_root_short",
            "help_root_long",
            "help_status_long",
            "help_queue_long",
            "help_queue__add_long",
            "help_queue__list_long",
            "help_completion_long",
            "help_internal_long",
            "skill_stub",
            "skill_guide",
            "skill_frontmatter",
            "skill_full",
            "skill_topics",
            "skill_topic_queue",
            "describe_root",
        ]
    );

    let custom = app.surface_cases(
        &SurfaceCrawl::builder()
            .without_root_help()
            .without_skill()
            .with_subcommand_describe()
            .with_completions()
            .exclude_paths(["internal", "queue list"])
            .exclude_names(["describe_completion"])
            .name_prefix("toy")
            .extra([SurfaceCase::new("custom_status", ["status", "--help"])])
            .build(),
    );
    let custom_names: Vec<&str> = custom.iter().map(|case| case.name.as_str()).collect();
    assert_eq!(
        custom_names,
        vec![
            "toy_help_status_long",
            "toy_help_queue_long",
            "toy_help_queue__add_long",
            "toy_help_completion_long",
            "toy_describe_root",
            "toy_describe_status",
            "toy_describe_queue__add",
            "toy_completion_bash",
            "toy_completion_zsh",
            "toy_completion_fish",
            "toy_completion_powershell",
            "toy_completion_elvish",
            "toy_custom_status",
        ]
    );

    let exclude_subtree = app.surface_cases(
        &SurfaceCrawl::builder()
            .without_root_help()
            .without_subcommand_help()
            .without_skill()
            .with_subcommand_describe()
            .exclude_paths(["queue"])
            .build(),
    );
    let subtree_names: Vec<&str> = exclude_subtree
        .iter()
        .map(|case| case.name.as_str())
        .collect();
    assert_eq!(
        subtree_names,
        vec![
            "describe_root",
            "describe_status",
            "describe_completion",
            "describe_internal",
        ]
    );
}

#[test]
fn catalog_matches_clap_metadata_and_input_schema() {
    let app = configured_app();
    let catalog = app.catalog();

    assert_eq!(catalog.name, "toy", "catalog carries binary name");
    assert_eq!(
        catalog.version.as_deref(),
        Some("1.2.3"),
        "catalog carries Clap version"
    );
    assert_eq!(
        catalog.about.as_deref(),
        Some("Manage tasks"),
        "catalog carries root about"
    );

    let add = catalog
        .command(&["queue", "add"])
        .expect("queue add exists in catalog");
    assert_eq!(add.mcp_name, "queue_add", "default MCP name joins with _");
    assert_eq!(
        add.aliases,
        vec!["new".to_owned()],
        "catalog preserves Clap aliases"
    );
    assert_eq!(
        add.input_schema["properties"]["priority"]["enum"],
        json!(["low", "normal", "high"]),
        "enum choices flow directly from Clap"
    );
    assert_eq!(
        add.input_schema["properties"]["priority"]["default"],
        json!("normal"),
        "default values flow directly from Clap"
    );
    assert_eq!(
        add.input_schema["required"],
        json!(["title"]),
        "required keys flow directly from Clap"
    );
    assert!(
        add.output_schema.is_some(),
        "registered output_schema is retained"
    );
    assert_eq!(add.errors.len(), 1, "registered error kind is retained");
    assert_eq!(add.examples.len(), 1, "registered example is retained");
    assert_eq!(
        serde_json::to_value(&add.examples[0]).expect("example JSON")["summary"],
        json!("Add a task via queue add"),
        "rich Text example summary serializes as plain text in JSON"
    );

    #[cfg(feature = "input-document")]
    {
        let direct = app
            .input_schema(&["queue", "add"])
            .expect("input_schema returns schema for queue add");
        assert_eq!(
            add.input_schema, direct,
            "CommandCatalog input_schema has zero drift from App::input_schema"
        );
    }

    let debug = catalog.command(&["debug"]).expect("hidden command present");
    assert!(debug.hidden, "Clap hidden flag recorded");
    assert!(
        !debug.expose.describe,
        "hidden command omitted from describe"
    );
    assert!(!debug.expose.skill, "hidden command omitted from skill");
    assert!(!debug.expose.mcp, "hidden command omitted from mcp");

    let completion = catalog
        .command(&["completion"])
        .expect("completion meta verb present");
    assert!(
        !completion.expose.mcp,
        "meta verb defaults to expose.mcp == false"
    );
    assert!(
        completion.expose.describe,
        "meta verb stays visible in describe"
    );
}

#[test]
fn describe_single_command_pretty_output_snapshots_cleanly() {
    let app = surface_app();
    let catalog = app.catalog();
    let entry = catalog.command(&["queue", "add"]).expect("queue add entry");
    let single = CatalogReport::Command {
        bin: "toy".to_owned(),
        entry: entry.clone(),
    };
    let pretty = View::new(&PRETTY, ColorMode::Never)
        .width(80)
        .capture(&single)
        .expect("capture single command pretty");
    insta::assert_snapshot!("describe_queue_add_pretty", pretty.text());
}

fn run_toy(app: App<ToyCli>, args: &[&str]) -> ExitCode {
    app.run_from(iter::once("toy").chain(args.iter().copied()), |_| {
        Ok(OkPayload { ok: true })
    })
}

#[test]
fn long_help_projects_single_line_examples_table_and_subcommand_examples() {
    let test = "long_help_projects_single_line_examples_table_and_subcommand_examples";
    let Some(output) = child::in_child(SCOPE, test, &[]) else {
        assert_eq!(
            child::case(|| run_toy(surface_app(), &["--help"])),
            ExitCode::SUCCESS
        );
        return;
    };
    insta::assert_snapshot!("help_projected_root_long", child::case_stdout(&output));
}

#[test]
fn short_help_skips_projected_examples_to_stay_brief() {
    let test = "short_help_skips_projected_examples_to_stay_brief";
    let Some(output) = child::in_child(SCOPE, test, &[]) else {
        assert_eq!(
            child::case(|| run_toy(surface_app(), &["-h"])),
            ExitCode::SUCCESS
        );
        return;
    };
    insta::assert_snapshot!("help_projected_root_short", child::case_stdout(&output));
}

#[test]
fn subcommand_long_help_projects_command_meta_examples() {
    let test = "subcommand_long_help_projects_command_meta_examples";
    let Some(output) = child::in_child(SCOPE, test, &[]) else {
        assert_eq!(
            child::case(|| run_toy(surface_app(), &["queue", "add", "--help"])),
            ExitCode::SUCCESS
        );
        return;
    };
    insta::assert_snapshot!("help_projected_queue_add_long", child::case_stdout(&output));
}

#[test]
fn long_help_projects_multiline_examples_as_ordered_sections() {
    let test = "long_help_projects_multiline_examples_as_ordered_sections";
    let Some(output) = child::in_child(SCOPE, test, &[]) else {
        let app = surface_app().skill(skill! {
            description: "Manage repository tasks deterministically.",
            examples {
                { "Inspect current " code("toy") " queue status" } => "toy status --json",
                { "Pipe " code("status") " into " code("jq") } => code_block("sh") {
                    "
                    toy status --json \\
                      | jq '.ok'
                    "
                },
            }
        });
        assert_eq!(child::case(|| run_toy(app, &["--help"])), ExitCode::SUCCESS);
        return;
    };
    insta::assert_snapshot!(
        "help_projected_multiline_sections",
        child::case_stdout(&output)
    );
}

#[test]
fn without_help_examples_suppresses_projected_examples_on_long_help() {
    let test = "without_help_examples_suppresses_projected_examples_on_long_help";
    let Some(output) = child::in_child(SCOPE, test, &[]) else {
        assert_eq!(
            child::case(|| run_toy(surface_app().without_help_examples(), &["--help"])),
            ExitCode::SUCCESS
        );
        return;
    };
    let stdout = child::case_stdout(&output);
    assert!(
        !stdout.lines().any(|line| line == "Examples"),
        "without_help_examples omits projected Examples section; stdout={stdout:?}"
    );
}

#[rstest]
#[case::describe_catalog(&["describe", "--format", "json"], ExitCode::SUCCESS)]
#[case::describe_single(&["describe", "queue", "add", "--format", "json"], ExitCode::SUCCESS)]
#[case::describe_missing(&["describe", "nope", "--format", "json"], ExitCode::from(2))]
#[case::skill_help(&["skill", "--help"], ExitCode::SUCCESS)]
#[case::skill_default(&["skill"], ExitCode::SUCCESS)]
#[case::skill_stub(&["skill", "--stub"], ExitCode::SUCCESS)]
#[case::skill_frontmatter(&["skill", "--frontmatter"], ExitCode::SUCCESS)]
#[case::skill_pretty(&["skill", "--format", "pretty"], ExitCode::SUCCESS)]
#[case::skill_topics_pretty(&["skill", "--topics", "--format", "pretty"], ExitCode::SUCCESS)]
#[case::skill_full_pretty(&["skill", "--full", "--format", "pretty"], ExitCode::SUCCESS)]
#[case::skill_full_frontmatter(&["skill", "--full", "--frontmatter"], ExitCode::SUCCESS)]
#[case::skill_missing_topic(&["skill", "missing-topic"], ExitCode::from(2))]
#[case::skill_bad_format(&["skill", "--format", "xml"], ExitCode::from(2))]
fn builtin_describe_and_skill_modes_dispatch_with_expected_exit_codes(
    #[case] args: &[&str],
    #[case] expected: ExitCode,
) {
    assert_eq!(run_toy(configured_app(), args), expected, "args: {args:?}");
}

#[test]
fn disabling_builtin_describe_and_skill_returns_usage_exit() {
    assert_eq!(
        run_toy(configured_app().without_describe(), &["describe"]),
        ExitCode::from(2),
        "without_describe disables built-in describe verb"
    );
    assert_eq!(
        run_toy(configured_app().without_skill(), &["skill"]),
        ExitCode::from(2),
        "without_skill disables built-in skill verb"
    );
}

#[cfg(feature = "usage")]
#[test]
fn usage_spec_hides_commands_excluded_by_exposure() {
    use std::cell::Cell;
    use std::rc::Rc;

    let internal_hidden = Rc::new(Cell::new(false));
    let status_hidden = Rc::new(Cell::new(true));
    let ih = Rc::clone(&internal_hidden);
    let sh = Rc::clone(&status_hidden);

    let exit = configured_app()
        .mounted_as("toy")
        .usage_spec(move |cmd, _| {
            ih.set(
                cmd.find_subcommand("internal")
                    .expect("internal exists")
                    .is_hide_set(),
            );
            sh.set(
                cmd.find_subcommand("status")
                    .expect("status exists")
                    .is_hide_set(),
            );
            String::new()
        })
        .run_from(["toy", "--usage-spec"], |_| Ok(OkPayload { ok: true }));

    assert_eq!(exit, ExitCode::SUCCESS, "usage-spec short-circuit exits 0");
    assert!(
        internal_hidden.get(),
        "Exposure::hide_from_usage_spec hides subcommand before rendering"
    );
    assert!(
        !status_hidden.get(),
        "visible command stays unhidden in usage-spec"
    );
}

#[derive(Parser)]
#[command(name = "toy", version = "1.2.3", about = "Control toys")]
struct SurfaceParityCli {
    #[arg(short, long, global = true, help = "Select a profile")]
    profile: Option<String>,
    #[command(subcommand)]
    command: SurfaceParityCommands,
}

#[derive(Subcommand)]
enum SurfaceParityCommands {
    /// Show current state.
    #[command(alias = "state", visible_alias = "ls")]
    Status {
        /// Include archived records.
        #[arg(long, action = ArgAction::SetTrue)]
        archived: bool,
    },
    /// Mutate one entry.
    Entry {
        #[command(subcommand)]
        command: SurfaceParityEntryCommand,
    },
    #[command(hide = true)]
    Internal,
}

#[derive(Subcommand)]
enum SurfaceParityEntryCommand {
    /// Create one entry.
    Add {
        /// Entry name.
        name: String,
    },
}

#[test]
fn catalog_extracts_arguments_groups_top_level_and_inherited_globals() {
    let catalog = CommandCatalog::for_cli::<SurfaceParityCli>("toy");
    assert_eq!(catalog.name, "toy");
    assert_eq!(catalog.version.as_deref(), Some("1.2.3"));
    assert_eq!(catalog.about.as_deref(), Some("Control toys"));
    assert!(
        catalog
            .arguments
            .iter()
            .any(|arg| arg.long.as_deref() == Some("profile")),
        "root catalog arguments include --profile"
    );
    assert!(
        catalog
            .arguments
            .iter()
            .all(|arg| !matches!(arg.id.as_str(), "help" | "version")),
        "generated help/version flags stay out of declared arguments"
    );

    let top = catalog.top_level();
    let top_names: Vec<&str> = top.iter().map(|item| item.name).collect();
    assert_eq!(
        top_names,
        vec!["status", "entry", "internal"],
        "top_level preserves Clap declaration order across leaves and groups"
    );
    assert_eq!(top[0].visible_aliases, ["ls"]);
    assert_eq!(top[0].aliases, ["state", "ls"]);
    assert!(!top[0].hidden);
    assert_eq!(top[1].about, Some("Mutate one entry"));
    assert!(top[2].hidden);

    let status = catalog.command(&["status"]).expect("status entry exists");
    assert_eq!(status.visible_aliases, ["ls"]);
    assert_eq!(status.arguments.len(), 1);
    assert_eq!(status.arguments[0].long.as_deref(), Some("archived"));
    assert!(!status.arguments[0].accepts_input);
    assert_eq!(
        status.arguments[0].requirement,
        ArgumentRequirement::Optional
    );
    assert_eq!(status.inherited_arguments.len(), 1);
    assert_eq!(
        status.inherited_arguments[0].long.as_deref(),
        Some("profile")
    );
    assert_eq!(status.inherited_arguments[0].scope, ArgumentScope::Global);

    let add = catalog
        .command(&["entry", "add"])
        .expect("entry add command exists");
    assert_eq!(add.arguments[0].index, Some(1));
    assert_eq!(add.arguments[0].requirement, ArgumentRequirement::Required);
    assert_eq!(add.inherited_arguments.len(), 1);
    assert_eq!(add.inherited_arguments[0].long.as_deref(), Some("profile"));

    let entry_group = catalog.group(&["entry"]).expect("entry group exists");
    assert_eq!(entry_group.about.as_deref(), Some("Mutate one entry"));
    assert_eq!(entry_group.inherited_arguments.len(), 1);

    let serialized = serde_json::to_value(&catalog).expect("catalog serializes to JSON");
    assert_eq!(serialized["name"], "toy");
}

#[derive(Parser)]
struct ShortsCli {
    #[arg(long, global = true)]
    verbose: bool,
    #[command(subcommand)]
    command: ShortsCommand,
}

#[derive(Subcommand)]
enum ShortsCommand {
    Status {
        #[arg(long)]
        archived: bool,
    },
    #[command(hide = true)]
    Internal {
        #[arg(long)]
        secret: bool,
    },
}

#[derive(Parser)]
struct ShortAliasCli {
    #[arg(long, visible_short_alias = 'x')]
    expanded: bool,
}

#[derive(Parser)]
struct HiddenShortAliasCli {
    #[arg(long, short_alias = 'x')]
    expanded: bool,
}

#[derive(Parser)]
struct OwnedFile {
    #[command(flatten)]
    format: FormatLong,
    #[command(flatten)]
    color: ColorLong,
    #[arg(short = 'f', long)]
    file: Option<String>,
    #[arg(short = 'c', long)]
    config: Option<String>,
}

#[derive(Parser)]
struct DefaultOutput {
    #[command(flatten)]
    output: OutputArgs,
}

#[test]
fn catalog_require_shorts_reports_missing_long_only_flags_once() {
    let catalog = CommandCatalog::for_cli::<ShortsCli>("toy");
    assert_eq!(
        catalog.long_options_without_short(),
        [
            (String::new(), "verbose".to_owned()),
            ("status".to_owned(), "archived".to_owned()),
            ("internal".to_owned(), "secret".to_owned()),
        ]
    );
    let error = catalog
        .require_shorts([])
        .expect_err("three flags are long-only");
    assert_eq!(
        error,
        "long option has no short: --verbose, status --archived, internal --secret"
    );
    catalog
        .require_shorts(["--verbose", "status --archived", "internal --secret"])
        .expect("allow list covers every long-only flag");
    let nested_err = catalog
        .require_shorts(["--verbose", "--archived", "internal --secret"])
        .expect_err("root allowance must not exempt nested flag");
    assert_eq!(nested_err, "long option has no short: status --archived");

    CommandCatalog::for_cli::<ShortAliasCli>("toy")
        .require_shorts([])
        .expect("visible short alias satisfies contract");

    let hidden_err = CommandCatalog::for_cli::<HiddenShortAliasCli>("toy")
        .require_shorts([])
        .expect_err("hidden short alias does not satisfy contract");
    assert_eq!(hidden_err, "long option has no short: --expanded");

    let owned = CommandCatalog::for_cli::<OwnedFile>("x");
    let owned_err = owned
        .require_shorts([])
        .expect_err("FormatLong and ColorLong flags are long-only");
    let reported: BTreeSet<&str> = owned_err
        .strip_prefix("long option has no short: ")
        .expect("require_shorts prefix")
        .split(", ")
        .collect();
    assert_eq!(
        reported,
        BTreeSet::from(["--format", "--json", "--color", "--no-color", "--stream"])
    );
    owned
        .require_shorts(["--format", "--json", "--color", "--no-color", "--stream"])
        .expect("allow list matches FormatLong + ColorLong");

    CommandCatalog::for_cli::<DefaultOutput>("x")
        .require_shorts(["--json", "--stream", "--no-color"])
        .expect("OutputArgs leaves only json, stream, and no-color without shorts");
}
