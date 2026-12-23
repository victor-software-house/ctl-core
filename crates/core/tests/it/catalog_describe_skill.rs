//! Single-source `CommandCatalog`, built-in `describe`, `skill`, and
//! `--usage-spec` visibility alignment tests.
use std::collections::BTreeSet;

use clap::{ArgAction, ValueEnum};
use ctl_core::catalog::{
    ArgumentRequirement, ArgumentScope, CatalogReport, CommandExample, CommandHints, CommandMeta,
    ErrorKindDoc, Exposure,
};
use ctl_core::format::{JSON, PRETTY};
use ctl_core::prelude::*;
use serde::Serialize;
use serde_json::json;

#[derive(Clone, Copy, ValueEnum)]
enum Priority {
    Low,
    Normal,
    High,
}

#[derive(Parser)]
#[command(version = "1.2.3", about = "Manage tasks")]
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

fn configured_app() -> App<ToyCli> {
    App::<ToyCli>::new("toy")
        .view(|cli| cli.output.view())
        .command_meta(
            CommandMeta::new(["status"])
                .hints(CommandHints::new().read_only().idempotent())
                .as_resource(),
        )
        .command_meta(
            CommandMeta::new(["queue", "add"])
                .hints(CommandHints::new())
                .output_schema(json!({
                    "type": "object",
                    "properties": { "ok": { "type": "boolean" } },
                    "required": ["ok"],
                }))
                .error(ErrorKindDoc::new("conflict", 3, "Duplicate task title"))
                .example(
                    CommandExample::new("Add a task", "toy queue add --title ship")
                        .input_json(json!({ "title": "ship" })),
                ),
        )
        .command_meta(CommandMeta::new(["internal"]).expose(Exposure::all().hide_from_usage_spec()))
        .skill(
            SkillDoc::new()
                .description(SkillDescription::from_static(
                    "Manage repository tasks deterministically.",
                ))
                .section(
                    "Triggers",
                    Document::new().bullets(["Use when managing repository tasks."]),
                )
                .section(
                    "Constraints",
                    Document::new().bullets(["Never pass secrets on the command line."]),
                )
                .section(
                    "Workflows",
                    Document::new().bullets([Text::plain("Run ")
                        .code("toy status")
                        .text(" before mutating the queue.")]),
                )
                .topic(
                    SkillTopic::new(
                        TopicSlug::from_static("queue"),
                        "Queue workflows and priority levels",
                        Document::new().paragraph(
                            Text::plain("Use ")
                                .code("toy queue add --title <TITLE>")
                                .text(" to append tasks."),
                        ),
                    )
                    .alias("tasks")
                    .keyword("priority"),
                ),
        )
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
fn describe_report_renders_json_and_pretty_deterministically() {
    let app = configured_app();
    let catalog = app.catalog();
    let report = CatalogReport::Catalog(catalog.for_describe());

    let json_out = View::new(&JSON, ColorMode::Never)
        .capture(&report)
        .expect("capture catalog JSON");
    let parsed: serde_json::Value =
        serde_json::from_str(json_out.text()).expect("describe JSON parses");
    assert_eq!(parsed["name"], "toy", "JSON report carries binary name");
    let paths: Vec<&str> = parsed["commands"]
        .as_array()
        .expect("commands array")
        .iter()
        .map(|entry| entry["mcp_name"].as_str().expect("mcp_name string"))
        .collect();
    assert_eq!(
        paths,
        vec![
            "status",
            "queue_add",
            "queue_list",
            "completion",
            "internal"
        ],
        "describe catalog lists visible leaf commands and excludes hidden commands"
    );

    let entry = catalog.command(&["queue", "add"]).expect("queue add entry");
    let single = CatalogReport::Command {
        bin: "toy".to_owned(),
        entry: entry.clone(),
    };
    let pretty = View::new(&PRETTY, ColorMode::Never)
        .width(80)
        .capture(&single)
        .expect("capture single command pretty");
    let missing: Vec<_> = ["toy queue add", "conflict"]
        .into_iter()
        .filter(|needle| !pretty.text().contains(needle))
        .collect();
    assert!(
        missing.is_empty(),
        "pretty command report missing {missing:?} in {}",
        pretty.text()
    );
}

#[test]
fn skill_markdown_is_deterministic_and_reflects_catalog() {
    let app = configured_app();
    let catalog = app.catalog();
    let doc = app.skill_doc();

    let first = doc.render_guide(&catalog);
    let second = doc.render_guide(&catalog);
    assert_eq!(first, second, "render_guide output is deterministic");
    let stub = doc.render_stub(&catalog);
    let header_lines: Vec<&str> = stub.lines().take(2).collect();
    assert_eq!(
        header_lines,
        vec!["---", "name: toy"],
        "skill stub begins with YAML frontmatter"
    );
    app.verify_skill_stub(&stub)
        .expect("configured app skill passes contract and stub check");

    let lines: Vec<&str> = first.lines().collect();
    let has_triggers = lines.contains(&"## Triggers");
    assert!(has_triggers, "skill output includes Triggers section");
    let listed_commands: Vec<&str> = lines
        .iter()
        .filter_map(|line| line.strip_prefix("| `")?.split('`').next())
        .filter(|cell| cell.starts_with("toy "))
        .collect();
    assert_eq!(
        listed_commands,
        vec![
            "toy status",
            "toy queue add",
            "toy queue list",
            "toy completion",
            "toy internal",
        ],
        "skill output lists visible commands and omits hidden commands"
    );
    let has_conflict_row = lines.contains(&"| `conflict` | 3 | Duplicate task title |");
    assert!(has_conflict_row, "skill output includes error kinds table");
    assert_eq!(
        lines.last().copied(),
        Some("[toy:skill] end of guide v1.2.3"),
        "live skill guide ends with versioned sentinel"
    );
}

#[test]
fn built_in_describe_and_skill_verbs_can_run_and_be_disabled() {
    let exit_catalog = configured_app().run_from(["toy", "describe", "--format", "json"], |_| {
        Ok(OkPayload { ok: true })
    });
    assert_eq!(
        exit_catalog,
        ExitCode::SUCCESS,
        "built-in describe succeeds"
    );

    let exit_single = configured_app().run_from(
        ["toy", "describe", "queue", "add", "--format", "json"],
        |_| Ok(OkPayload { ok: true }),
    );
    assert_eq!(
        exit_single,
        ExitCode::SUCCESS,
        "built-in describe <path> succeeds"
    );

    let exit_missing = configured_app()
        .run_from(["toy", "describe", "nope", "--format", "json"], |_| {
            Ok(OkPayload { ok: true })
        });
    assert_eq!(
        exit_missing,
        ExitCode::from(2),
        "built-in describe exits 2 for unknown command path"
    );

    let exit_disabled_describe = configured_app()
        .without_describe()
        .run_from(["toy", "describe"], |_| Ok(OkPayload { ok: true }));
    assert_eq!(
        exit_disabled_describe,
        ExitCode::from(2),
        "without_describe disables built-in describe verb"
    );

    let exit_skill = configured_app().run_from(["toy", "skill"], |_| Ok(OkPayload { ok: true }));
    assert_eq!(exit_skill, ExitCode::SUCCESS, "built-in skill succeeds");

    let exit_disabled_skill = configured_app()
        .without_skill()
        .run_from(["toy", "skill"], |_| Ok(OkPayload { ok: true }));
    assert_eq!(
        exit_disabled_skill,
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

#[test]
fn skill_pretty_format_and_modes_dispatch_cleanly() {
    let run = |argv: &[&str]| {
        configured_app().run_from(argv.iter().copied(), |_| Ok(OkPayload { ok: true }))
    };
    assert_eq!(run(&["toy", "skill", "--help"]), ExitCode::SUCCESS);
    assert_eq!(run(&["toy", "skill", "--stub"]), ExitCode::SUCCESS);
    assert_eq!(run(&["toy", "skill", "--frontmatter"]), ExitCode::SUCCESS);
    assert_eq!(
        run(&["toy", "skill", "--format", "pretty"]),
        ExitCode::SUCCESS
    );
    assert_eq!(
        run(&["toy", "skill", "--topics", "--format", "pretty"]),
        ExitCode::SUCCESS
    );
    assert_eq!(
        run(&["toy", "skill", "--full", "--format", "pretty"]),
        ExitCode::SUCCESS
    );
    assert_eq!(
        run(&["toy", "skill", "--full", "--frontmatter"]),
        ExitCode::SUCCESS
    );
    assert_eq!(run(&["toy", "skill", "missing-topic"]), ExitCode::from(2));
    assert_eq!(run(&["toy", "skill", "--format", "xml"]), ExitCode::from(2));
}
