//! Single-source command catalog derived from Clap commands and optional
//! per-command [`CommandMeta`].
//!
//! One [`CommandCatalog`] feeds `<cli> describe`, `<cli> skill`, `--usage-spec`
//! visibility alignment, and the MCP tool and resource registry so flags,
//! defaults, choices, and schemas cannot drift apart.

use std::collections::BTreeMap;

use clap::Command;
use serde::Serialize;
use serde_json::Value;

use crate::app::schema;
use crate::document::{Document, Fields, Section, Table};
use crate::view::Present;

#[cfg(feature = "skill")]
pub mod skill;

/// Subcommand names that belong to framework meta-verbs and default to
/// `expose.mcp = false`.
const META_VERBS: &[&str] = &["help", "completion", "describe", "skill", "mcp"];

/// Behavioral annotations carried on a command and mapped to MCP tool hints.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors the four MCP ToolAnnotations hints"
)]
pub struct CommandHints {
    /// Whether the command reads state without modifying it.
    pub read_only: bool,
    /// Whether the command may perform destructive updates.
    pub destructive: bool,
    /// Whether repeating the command with the same arguments has no additional
    /// effect.
    pub idempotent: bool,
    /// Whether the command interacts with external systems outside the local
    /// workspace.
    pub open_world: bool,
}

impl CommandHints {
    /// All hints cleared (`false`).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            read_only: false,
            destructive: false,
            idempotent: false,
            open_world: false,
        }
    }

    /// Mark the command as read-only.
    #[must_use]
    pub const fn read_only(mut self) -> Self {
        self.read_only = true;
        self
    }

    /// Mark the command as destructive.
    #[must_use]
    pub const fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }

    /// Mark the command as idempotent.
    #[must_use]
    pub const fn idempotent(mut self) -> Self {
        self.idempotent = true;
        self
    }

    /// Mark the command as interacting with external systems.
    #[must_use]
    pub const fn open_world(mut self) -> Self {
        self.open_world = true;
        self
    }
}

/// Which surfaces expose a command.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one independent boolean flag per output surface"
)]
pub struct Exposure {
    /// Visible in CLI help.
    pub cli: bool,
    /// Included in `--usage-spec` output.
    pub usage_spec: bool,
    /// Included in `<cli> describe` output.
    pub describe: bool,
    /// Included in `<cli> skill` output.
    pub skill: bool,
    /// Registered as an MCP tool.
    pub mcp: bool,
}

impl Default for Exposure {
    fn default() -> Self {
        Self {
            cli: true,
            usage_spec: true,
            describe: true,
            skill: true,
            mcp: true,
        }
    }
}

impl Exposure {
    /// Expose on every surface.
    #[must_use]
    pub const fn all() -> Self {
        Self {
            cli: true,
            usage_spec: true,
            describe: true,
            skill: true,
            mcp: true,
        }
    }

    /// Hide from every surface.
    #[must_use]
    pub const fn hidden() -> Self {
        Self {
            cli: false,
            usage_spec: false,
            describe: false,
            skill: false,
            mcp: false,
        }
    }

    /// Default exposure for meta verbs (`help`, `completion`, `describe`,
    /// `skill`, `mcp`): visible everywhere except MCP tools.
    #[must_use]
    pub const fn meta() -> Self {
        Self {
            cli: true,
            usage_spec: true,
            describe: true,
            skill: true,
            mcp: false,
        }
    }

    /// Hide the command from CLI help visibility.
    #[must_use]
    pub const fn hide_from_cli(mut self) -> Self {
        self.cli = false;
        self
    }

    /// Hide the command from `--usage-spec`.
    #[must_use]
    pub const fn hide_from_usage_spec(mut self) -> Self {
        self.usage_spec = false;
        self
    }

    /// Hide the command from `<cli> describe`.
    #[must_use]
    pub const fn hide_from_describe(mut self) -> Self {
        self.describe = false;
        self
    }

    /// Hide the command from `<cli> skill`.
    #[must_use]
    pub const fn hide_from_skill(mut self) -> Self {
        self.skill = false;
        self
    }

    /// Exclude the command from MCP `tools/list` and `tools/call`.
    #[must_use]
    pub const fn hide_from_mcp(mut self) -> Self {
        self.mcp = false;
        self
    }

    /// Include the command in MCP `tools/list` and `tools/call`.
    #[must_use]
    pub const fn expose_to_mcp(mut self) -> Self {
        self.mcp = true;
        self
    }
}

/// Stable error kind and exit code documented for a command.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ErrorKindDoc {
    /// Machine-readable `kind` string carried in
    /// [`ErrorBody`](crate::model::ErrorBody).
    pub kind: String,
    /// Process exit code associated with `kind`.
    pub exit_code: u8,
    /// Short plain description of when the error occurs.
    pub description: String,
}

impl ErrorKindDoc {
    /// Create a documented error kind.
    #[must_use]
    pub fn new(kind: impl Into<String>, exit_code: u8, description: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            exit_code,
            description: description.into(),
        }
    }
}

/// Example invocation for a command, optionally paired with an input JSON
/// object.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct CommandExample {
    /// Short description of what the example demonstrates.
    pub summary: String,
    /// Command line showing how to invoke the example.
    pub invocation: String,
    /// Optional JSON object matching the command's input schema.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_json: Option<Value>,
}

impl CommandExample {
    /// Create an example with a summary and command-line invocation.
    #[must_use]
    pub fn new(summary: impl Into<String>, invocation: impl Into<String>) -> Self {
        Self {
            summary: summary.into(),
            invocation: invocation.into(),
            input_json: None,
        }
    }

    /// Attach a JSON input object matching the command's input schema.
    #[must_use]
    pub fn input_json(mut self, input: Value) -> Self {
        self.input_json = Some(input);
        self
    }
}

/// Optional metadata registered on
/// [`App::command_meta`](crate::App::command_meta) for one command path.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommandMeta {
    path: Vec<String>,
    hints: CommandHints,
    expose: Option<Exposure>,
    output_schema: Option<Value>,
    errors: Vec<ErrorKindDoc>,
    examples: Vec<CommandExample>,
    mcp_name: Option<String>,
    as_resource: bool,
}

impl CommandMeta {
    /// Create metadata targeting the command at `path` (pass an empty slice for
    /// a root-only CLI).
    #[must_use]
    pub fn new<I, S>(path: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            path: path.into_iter().map(Into::into).collect(),
            hints: CommandHints::new(),
            expose: None,
            output_schema: None,
            errors: Vec::new(),
            examples: Vec::new(),
            mcp_name: None,
            as_resource: false,
        }
    }

    /// Set the behavioral hints for the command.
    #[must_use]
    pub const fn hints(mut self, hints: CommandHints) -> Self {
        self.hints = hints;
        self
    }

    /// Override surface visibility for the command.
    #[must_use]
    pub const fn expose(mut self, expose: Exposure) -> Self {
        self.expose = Some(expose);
        self
    }

    /// Attach a JSON Schema describing the command's serialized output.
    #[must_use]
    pub fn output_schema(mut self, schema: Value) -> Self {
        self.output_schema = Some(schema);
        self
    }

    /// Document one stable error kind the command can return.
    #[must_use]
    pub fn error(mut self, doc: ErrorKindDoc) -> Self {
        self.errors.push(doc);
        self
    }

    /// Add one example invocation for the command.
    #[must_use]
    pub fn example(mut self, example: CommandExample) -> Self {
        self.examples.push(example);
        self
    }

    /// Override the default MCP tool name (`<path joined with _>`).
    #[must_use]
    pub fn mcp_name(mut self, name: impl Into<String>) -> Self {
        self.mcp_name = Some(name.into());
        self
    }

    /// Opt a read-only zero-required-argument command in as a
    /// `ctl://<bin>/<path>` MCP resource.
    #[must_use]
    #[expect(
        clippy::wrong_self_convention,
        reason = "consuming builder method matching CTC-076 CommandMeta API"
    )]
    pub const fn as_resource(mut self) -> Self {
        self.as_resource = true;
        self
    }

    /// Command path segments targeted by this metadata.
    #[must_use]
    pub fn path(&self) -> &[String] {
        &self.path
    }

    /// Configured exposure override, if any.
    #[must_use]
    pub const fn exposure(&self) -> Option<Exposure> {
        self.expose
    }
}

/// Complete catalog description of one executable command.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct CommandEntry {
    /// Subcommand path segments (empty for a root-only CLI).
    pub path: Vec<String>,
    /// Short summary from Clap's `about`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    /// Detailed description from Clap's `long_about`, when distinct from
    /// `about`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub long_about: Option<String>,
    /// Whether Clap marks the command as hidden.
    pub hidden: bool,
    /// Visible and all configured aliases on the leaf command.
    pub aliases: Vec<String>,
    /// JSON Schema for the command's arguments (reusing `App::input_schema`).
    pub input_schema: Value,
    /// Optional JSON Schema for the command's serialized output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_schema: Option<Value>,
    /// Behavioral hints for agents and MCP clients.
    pub hints: CommandHints,
    /// Documented error kinds for this command.
    pub errors: Vec<ErrorKindDoc>,
    /// Example invocations for this command.
    pub examples: Vec<CommandExample>,
    /// Surfaces on which this command is exposed.
    pub expose: Exposure,
    /// MCP tool name (`path` joined with `_`, or `CommandMeta::mcp_name`).
    pub mcp_name: String,
    /// Whether the command opts in as an MCP resource when read-only with no
    /// required inputs.
    pub as_resource: bool,
}

impl CommandEntry {
    /// Display string combining `bin` and `self.path`.
    #[must_use]
    pub fn invocation(&self, bin: &str) -> String {
        if self.path.is_empty() {
            bin.to_owned()
        } else {
            format!("{bin} {}", self.path.join(" "))
        }
    }
}

/// Single-source command catalog for one CLI binary.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct CommandCatalog {
    /// Binary name configured on [`App`](crate::App).
    pub name: String,
    /// Version string declared on the root Clap command, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Root summary declared on the root Clap command, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    /// Leaf commands in declaration order.
    pub commands: Vec<CommandEntry>,
}

impl CommandCatalog {
    /// Build a catalog by walking `command` once and merging any matching
    /// [`CommandMeta`].
    pub(crate) fn build(
        bin: &str,
        command: &Command,
        reserved: &[&str],
        meta: &[CommandMeta],
    ) -> Self {
        let mut built = command.clone();
        built.build();
        let meta_map: BTreeMap<&[String], &CommandMeta> = meta
            .iter()
            .map(|entry| (entry.path.as_slice(), entry))
            .collect();
        let mut commands = Vec::new();
        let mut path = Vec::new();
        collect_entries(
            bin,
            &built,
            &built,
            reserved,
            &meta_map,
            &mut path,
            false,
            &mut commands,
        );
        Self {
            name: bin.to_owned(),
            version: built.get_version().map(str::to_owned),
            about: built.get_about().map(ToString::to_string),
            commands,
        }
    }

    /// Look up one command entry by its exact path segments.
    #[must_use]
    pub fn command(&self, path: &[&str]) -> Option<&CommandEntry> {
        self.commands.iter().find(|entry| {
            entry.path.len() == path.len()
                && entry
                    .path
                    .iter()
                    .zip(path)
                    .all(|(left, right)| left == right)
        })
    }

    /// Return a copy containing only commands visible to `<cli> describe`.
    #[must_use]
    pub fn for_describe(&self) -> Self {
        Self {
            name: self.name.clone(),
            version: self.version.clone(),
            about: self.about.clone(),
            commands: self
                .commands
                .iter()
                .filter(|entry| entry.expose.describe)
                .cloned()
                .collect(),
        }
    }

    /// Return a copy containing only commands exposed to MCP clients.
    #[must_use]
    pub fn for_mcp(&self) -> Self {
        Self {
            name: self.name.clone(),
            version: self.version.clone(),
            about: self.about.clone(),
            commands: self
                .commands
                .iter()
                .filter(|entry| entry.expose.mcp)
                .cloned()
                .collect(),
        }
    }

    /// Iterate commands exposed to `<cli> skill`.
    pub fn skill_commands(&self) -> impl Iterator<Item = &CommandEntry> {
        self.commands.iter().filter(|entry| entry.expose.skill)
    }

    /// Iterate commands exposed as MCP tools.
    pub fn mcp_tools(&self) -> impl Iterator<Item = &CommandEntry> {
        self.commands.iter().filter(|entry| entry.expose.mcp)
    }
}

#[expect(
    clippy::too_many_arguments,
    clippy::fn_params_excessive_bools,
    reason = "private recursive tree walker carrying parent hidden state"
)]
fn collect_entries(
    bin: &str,
    root: &Command,
    level: &Command,
    reserved: &[&str],
    meta_map: &BTreeMap<&[String], &CommandMeta>,
    path: &mut Vec<String>,
    parent_hidden: bool,
    out: &mut Vec<CommandEntry>,
) {
    let children: Vec<&Command> = level
        .get_subcommands()
        .filter(|sub| sub.get_name() != "help")
        .collect();
    if children.is_empty() {
        out.push(build_entry(
            bin,
            root,
            level,
            reserved,
            meta_map,
            path,
            parent_hidden || level.is_hide_set(),
        ));
        return;
    }
    let inherited_hidden = parent_hidden || level.is_hide_set();
    for child in children {
        path.push(child.get_name().to_owned());
        collect_entries(
            bin,
            root,
            child,
            reserved,
            meta_map,
            path,
            inherited_hidden,
            out,
        );
        path.pop();
    }
}

#[expect(
    clippy::fn_params_excessive_bools,
    reason = "private entry builder carrying computed hidden state"
)]
fn build_entry(
    bin: &str,
    root: &Command,
    level: &Command,
    reserved: &[&str],
    meta_map: &BTreeMap<&[String], &CommandMeta>,
    path: &[String],
    hidden: bool,
) -> CommandEntry {
    let path_refs: Vec<&str> = path.iter().map(String::as_str).collect();
    let input_schema = schema::input_schema(root, &path_refs, reserved).unwrap_or_else(|| {
        serde_json::json!({
            "type": "object",
            "properties": {},
            "required": [],
            "additionalProperties": false,
        })
    });
    let about = level.get_about().map(ToString::to_string);
    let long_about = level
        .get_long_about()
        .map(ToString::to_string)
        .filter(|long| about.as_deref() != Some(long.as_str()));
    let aliases = level.get_all_aliases().map(str::to_owned).collect();
    let is_meta = path
        .first()
        .is_some_and(|first| META_VERBS.contains(&first.as_str()));
    let default_expose = if hidden {
        Exposure::hidden()
    } else if is_meta {
        Exposure::meta()
    } else {
        Exposure::all()
    };
    let meta = meta_map.get(path).copied();
    let default_mcp_name = if path.is_empty() {
        bin.to_owned()
    } else {
        path.join("_")
    };
    CommandEntry {
        path: path.to_vec(),
        about,
        long_about,
        hidden,
        aliases,
        input_schema,
        output_schema: meta.and_then(|item| item.output_schema.clone()),
        hints: meta.map_or_else(CommandHints::new, |item| item.hints),
        errors: meta.map_or_else(Vec::new, |item| item.errors.clone()),
        examples: meta.map_or_else(Vec::new, |item| item.examples.clone()),
        expose: meta.and_then(|item| item.expose).unwrap_or(default_expose),
        mcp_name: meta
            .and_then(|item| item.mcp_name.clone())
            .unwrap_or(default_mcp_name),
        as_resource: meta.is_some_and(|item| item.as_resource),
    }
}

/// Output payload returned by built-in `<cli> describe [path...]`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum CatalogReport {
    /// Whole CLI catalog (filtered to entries exposed to `describe`).
    Catalog(CommandCatalog),
    /// One command entry selected by path.
    Command {
        /// Binary name that owns the command.
        bin: String,
        /// Selected command entry.
        #[serde(flatten)]
        entry: CommandEntry,
    },
}

impl Present for CatalogReport {
    fn present(&self) -> Document {
        match self {
            Self::Catalog(catalog) => present_catalog(catalog),
            Self::Command { bin, entry } => present_entry(bin, entry),
        }
    }
}

fn present_catalog(catalog: &CommandCatalog) -> Document {
    let mut doc = Document::new().heading(catalog.name.clone());
    let mut fields = Fields::new();
    if let Some(version) = &catalog.version {
        fields = fields.row("version", version.clone());
    }
    if let Some(about) = &catalog.about {
        fields = fields.row("about", about.clone());
    }
    fields = fields.row("commands", catalog.commands.len().to_string());
    doc = doc.fields(fields);
    if !catalog.commands.is_empty() {
        let mut table = Table::new(["command", "summary", "mcp"]);
        for entry in &catalog.commands {
            let summary = entry.about.clone().unwrap_or_default();
            let mcp = if entry.expose.mcp {
                entry.mcp_name.clone()
            } else {
                "-".to_owned()
            };
            table = table.row([entry.invocation(&catalog.name), summary, mcp]);
        }
        doc = doc.table(table);
    }
    doc
}

fn present_entry(bin: &str, entry: &CommandEntry) -> Document {
    let mut doc = Document::new().heading(entry.invocation(bin));
    if let Some(about) = entry.long_about.as_ref().or(entry.about.as_ref()) {
        doc = doc.paragraph(about.clone());
    }
    let fields = Fields::new()
        .row(
            "mcp",
            if entry.expose.mcp {
                entry.mcp_name.clone()
            } else {
                "hidden".to_owned()
            },
        )
        .row("hints", format_hints(entry.hints));
    doc = doc.fields(fields);
    if let Some(props) = entry
        .input_schema
        .get("properties")
        .and_then(Value::as_object)
        && !props.is_empty()
    {
        let required = required_names(&entry.input_schema);
        let mut table = Table::new(["key", "type", "required", "description"]);
        for (name, schema) in props {
            let kind = schema
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("string");
            let req = if required.contains(&name.as_str()) {
                "yes"
            } else {
                "no"
            };
            let desc = schema
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("");
            table = table.row([name.as_str(), kind, req, desc]);
        }
        doc = doc.section(Section::new("Inputs", Document::new().table(table)));
    }
    if !entry.errors.is_empty() {
        let mut table = Table::new(["kind", "exit", "description"]);
        for error in &entry.errors {
            table = table.row([
                error.kind.as_str(),
                &error.exit_code.to_string(),
                error.description.as_str(),
            ]);
        }
        doc = doc.section(Section::new("Errors", Document::new().table(table)));
    }
    doc
}

pub(crate) fn format_hints(hints: CommandHints) -> String {
    let mut parts = Vec::new();
    if hints.read_only {
        parts.push("read-only");
    }
    if hints.destructive {
        parts.push("destructive");
    }
    if hints.idempotent {
        parts.push("idempotent");
    }
    if hints.open_world {
        parts.push("open-world");
    }
    if parts.is_empty() {
        "none".to_owned()
    } else {
        parts.join(", ")
    }
}

pub(crate) fn required_names(schema: &Value) -> Vec<&str> {
    schema
        .get("required")
        .and_then(Value::as_array)
        .map_or_default(|items| items.iter().filter_map(Value::as_str).collect())
}
