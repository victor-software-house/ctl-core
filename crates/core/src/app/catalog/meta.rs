//! Per-command metadata builders (`CommandMeta`, `CommandHints`, `Exposure`,
//! `ErrorKindDoc`, `CommandExample`) registered on
//! [`App::command_meta`](crate::App::command_meta).

use serde::Serialize;
use serde_json::Value;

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
    /// [`ErrorBody`](crate::model::ErrorBody). Serializes as `kind`.
    #[serde(rename = "kind")]
    pub code: String,
    /// Process exit code associated with `code`.
    pub exit_code: u8,
    /// Short plain description of when the error occurs.
    pub description: String,
}

impl ErrorKindDoc {
    /// Create a documented error kind.
    #[must_use]
    pub fn new(code: impl Into<String>, exit_code: u8, description: impl Into<String>) -> Self {
        Self {
            code: code.into(),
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

impl<S1: Into<String>, S2: Into<String>> From<(S1, S2)> for CommandExample {
    fn from((summary, invocation): (S1, S2)) -> Self {
        Self::new(summary, invocation)
    }
}

/// Optional metadata registered on
/// [`App::command_meta`](crate::App::command_meta) for one command path.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommandMeta {
    pub(super) path: Vec<String>,
    pub(super) hints: CommandHints,
    pub(super) expose: Option<Exposure>,
    pub(super) output_schema: Option<Value>,
    pub(super) errors: Vec<ErrorKindDoc>,
    pub(super) examples: Vec<CommandExample>,
    pub(super) mcp_name: Option<String>,
    pub(super) as_resource: bool,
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
