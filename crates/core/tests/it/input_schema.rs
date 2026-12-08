//! Tests for `App::input_schema`.
use clap::{ArgAction, ArgGroup, ValueEnum};
use ctl_core::prelude::*;
use serde_json::{Value, json};

#[derive(Clone, Copy, ValueEnum)]
enum Mode {
    Auto,
    Always,
    Never,
}

fn parse_uuid_like(raw: &str) -> Result<String, String> {
    if raw.len() == 36 {
        Ok(raw.to_owned())
    } else {
        Err("expected 36-char id".to_owned())
    }
}

#[derive(Parser)]
#[command(name = "toy", version = "0.1.0", about = "Toy CLI")]
struct Cli {
    #[command(flatten)]
    output: OutputArgs,

    /// Path to config file.
    #[arg(long, global = true)]
    config: Option<String>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Add an item.
    Add {
        /// Item title.
        #[arg(long)]
        title: String,

        /// Maximum retries.
        #[arg(long, default_value_t = 3)]
        retries: u16,

        /// Offset delta.
        #[arg(long)]
        offset: Option<i32>,

        /// Ratio threshold.
        #[arg(long)]
        ratio: Option<f64>,

        /// Run immediately.
        #[arg(long)]
        now: bool,

        /// Verbosity count.
        #[arg(short, long, action = ArgAction::Count)]
        verbose: u8,

        /// Mode choice.
        #[arg(long, value_enum, default_value_t = Mode::Auto)]
        mode: Mode,

        /// Tag list.
        #[arg(long, action = ArgAction::Append)]
        tag: Vec<String>,

        /// Delimited IDs.
        #[arg(long, value_delimiter = ',')]
        ids: Vec<u32>,

        /// Session to resume.
        #[arg(long, value_parser = parse_uuid_like)]
        session: Option<String>,

        /// Short-only flag (excluded from document schema).
        #[arg(short = 'x')]
        short_only: bool,

        /// `SetFalse` flag (excluded from document schema).
        #[arg(long, action = ArgAction::SetFalse)]
        no_cache: bool,

        /// Hidden internal flag.
        #[arg(long, hide = true)]
        internal: Option<String>,

        /// Target name.
        target: String,
    },

    /// Resolve conflicts and one-of groups.
    #[command(group = ArgGroup::new("source").required(true).multiple(false))]
    Fetch {
        #[arg(long, group = "source", conflicts_with = "offline")]
        url: Option<String>,

        #[arg(long, group = "source")]
        file: Option<String>,

        #[arg(long)]
        offline: bool,
    },

    /// Multi-member required group and exclusive flag.
    #[command(group = ArgGroup::new("inputs").required(true).multiple(true))]
    Batch {
        #[arg(long, group = "inputs")]
        file: Option<String>,

        #[arg(long, group = "inputs")]
        url: Option<String>,

        #[arg(long, exclusive = true)]
        list: bool,
    },

    /// Nested group.
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
}

#[derive(Subcommand)]
enum ConfigAction {
    /// Set a key.
    Set { key: String, setting: String },
}

fn app() -> App<Cli> {
    App::<Cli>::new("toy")
}

#[test]
fn add_schema_describes_scalars_arrays_enums_defaults_and_positionals() {
    let schema = app().input_schema(&["add"]).expect("add schema");
    assert_eq!(schema["type"], "object", "root schema is an object");
    assert_eq!(
        schema["additionalProperties"],
        Value::Bool(false),
        "unknown keys are closed"
    );

    let props = schema["properties"].as_object().expect("properties object");
    assert_eq!(
        props["title"],
        json!({
            "type": "string",
            "description": "Item title",
            "x-ctl-flag": "--title",
        }),
        "title string property"
    );
    assert_eq!(
        props["retries"],
        json!({
            "type": "integer",
            "minimum": 0,
            "maximum": 65535,
            "description": "Maximum retries",
            "default": 3,
            "x-ctl-flag": "--retries",
        }),
        "retries u16 property with default"
    );
    assert_eq!(props["offset"]["type"], "integer", "offset integer type");
    assert_eq!(props["offset"]["minimum"], i32::MIN, "offset i32 minimum");
    assert_eq!(props["offset"]["maximum"], i32::MAX, "offset i32 maximum");
    assert_eq!(props["ratio"]["type"], "number", "ratio float type");
    assert_eq!(props["now"]["type"], "boolean", "now bool type");
    assert_eq!(props["verbose"]["type"], "integer", "count integer type");
    assert_eq!(props["verbose"]["minimum"], 0, "count minimum 0");
    assert_eq!(props["verbose"]["maximum"], 255, "count maximum 255");
    assert_eq!(
        props["mode"],
        json!({
            "type": "string",
            "enum": ["auto", "always", "never"],
            "description": "Mode choice",
            "default": "auto",
            "x-ctl-flag": "--mode",
        }),
        "mode value_enum property"
    );
    assert_eq!(
        props["session"],
        json!({
            "type": "string",
            "description": "Session to resume",
            "x-ctl-flag": "--session",
        }),
        "custom value parser stays string with description"
    );
    assert_eq!(props["tag"]["type"], "array", "append array type");
    assert_eq!(props["tag"]["items"]["type"], "string", "append item type");
    assert_eq!(props["ids"]["type"], "array", "delimited array type");
    assert_eq!(
        props["ids"]["items"]["type"], "integer",
        "delimited item integer type"
    );
    assert_eq!(props["ids"]["items"]["minimum"], 0, "u32 minimum");
    assert_eq!(props["ids"]["items"]["maximum"], u32::MAX, "u32 maximum");
    assert_eq!(props["target"]["x-ctl-positional"], 0, "positional rank 0");
    assert_eq!(
        props["config"]["x-ctl-flag"], "--config",
        "global option propagated to subcommand"
    );
    assert_eq!(
        schema["required"],
        json!(["target", "title"]),
        "required keys sorted"
    );
}

#[rstest::rstest]
#[case::format("format")]
#[case::json("json")]
#[case::color("color")]
#[case::no_color("no-color")]
#[case::input("input")]
#[case::input_format("input-format")]
#[case::help("help")]
#[case::version("version")]
#[case::internal("internal")]
#[case::short_x("x")]
#[case::short_only("short-only")]
#[case::no_cache("no-cache")]
fn schema_excludes_output_input_help_version_hidden_short_only_and_set_false(
    #[case] excluded: &str,
) {
    let schema = app().input_schema(&["add"]).expect("add schema");
    let props = schema["properties"].as_object().expect("properties object");
    assert!(
        !props.contains_key(excluded),
        "unexpected property {excluded} in {props:?}"
    );
}

#[test]
fn schema_includes_conflicts_and_required_groups() {
    let schema = app().input_schema(&["fetch"]).expect("fetch schema");
    assert_eq!(
        schema["x-ctl-conflicts"],
        json!([["file", "url"], ["offline", "url"]]),
        "exclusive group pair and conflicts_with pair"
    );
    assert_eq!(
        schema["x-ctl-one-of"],
        json!([["file", "url"]]),
        "required group key set"
    );
    assert_eq!(schema["required"], json!([]), "empty required list");

    let batch = app().input_schema(&["batch"]).expect("batch schema");
    assert_eq!(
        batch["x-ctl-one-of"],
        json!([["file", "url"]]),
        "multiple-member required group still appears in x-ctl-one-of"
    );
    assert_eq!(
        batch["x-ctl-conflicts"],
        json!([
            ["config", "list"],
            ["file", "list"],
            ["list", "quiet"],
            ["list", "url"]
        ]),
        "exclusive flag pairs with every other key; multiple group adds no pair"
    );
}

#[test]
fn nested_and_unknown_and_help_paths_resolve_accurately() {
    let nested = app()
        .input_schema(&["config", "set"])
        .expect("nested schema");
    let props = nested["properties"].as_object().expect("properties object");
    assert_eq!(props["key"]["x-ctl-positional"], 0, "first positional");
    assert_eq!(props["setting"]["x-ctl-positional"], 1, "second positional");
    assert_eq!(
        props["config"]["x-ctl-flag"], "--config",
        "global option propagated to nested subcommand"
    );
    assert_eq!(
        nested["required"],
        json!(["key", "setting"]),
        "both nested positionals required"
    );

    let root = app().input_schema(&[]).expect("root schema");
    assert_eq!(
        root["properties"]["config"]["x-ctl-flag"], "--config",
        "root global option"
    );

    assert!(
        app().input_schema(&["missing"]).is_none(),
        "unknown subcommand returns None"
    );
    assert!(
        app().input_schema(&["help"]).is_none(),
        "generated help subcommand returns None"
    );
    assert!(
        app().input_schema(&["config", "help"]).is_none(),
        "nested generated help subcommand returns None"
    );
}

#[test]
fn schema_excludes_custom_format_shorthands() {
    let schema = app()
        .formats(Formats::builtin())
        .input_schema(&["add"])
        .expect("add schema");
    let props = schema["properties"].as_object().expect("properties object");
    assert!(
        !props.contains_key("json"),
        "format shorthand excluded from input schema"
    );
}

#[test]
fn schema_returns_none_when_input_disabled() {
    assert!(
        app().without_input().input_schema(&["add"]).is_none(),
        "without_input disables input_schema"
    );
}
