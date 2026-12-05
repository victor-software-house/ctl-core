//! Single-source `CommandCatalog`, built-in `describe`, `skill`, and
//! `--usage-spec` visibility alignment tests.
#![cfg(all(feature = "describe", feature = "skill"))]

use clap::ValueEnum;
use ctl_core::catalog::skill::{SkillProse, render_skill};
use ctl_core::catalog::{
    CatalogReport, CommandExample, CommandHints, CommandMeta, ErrorKindDoc, Exposure,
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
        .with_skill_prose(
            SkillProse::new()
                .trigger("Use when managing repository tasks.")
                .constraint("Never pass secrets on the command line.")
                .workflow("Run `toy status` before mutating the queue."),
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
    assert!(
        pretty.text().contains("toy queue add"),
        "pretty command report includes command heading"
    );
    assert!(
        pretty.text().contains("conflict"),
        "pretty command report includes documented error kind"
    );
}

#[test]
fn skill_markdown_is_deterministic_and_reflects_catalog() {
    let app = configured_app();
    let catalog = app.catalog();
    let prose = SkillProse::new()
        .trigger("Use when managing repository tasks.")
        .constraint("Never pass secrets on the command line.")
        .workflow("Run `toy status` before mutating the queue.");

    let first = render_skill(&catalog, &prose);
    let second = render_skill(&catalog, &prose);
    assert_eq!(first, second, "render_skill output is deterministic");
    let header_lines: Vec<&str> = first.lines().take(2).collect();
    assert_eq!(
        header_lines,
        vec!["---", "name: toy"],
        "skill output begins with YAML frontmatter"
    );
    let lines: Vec<&str> = first.lines().collect();
    assert!(
        lines.iter().any(|line| *line == "## Triggers"),
        "skill output includes Triggers section"
    );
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
    assert!(
        lines
            .iter()
            .any(|line| *line == "| `conflict` | 3 | Duplicate task title |"),
        "skill output includes error kinds table"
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
