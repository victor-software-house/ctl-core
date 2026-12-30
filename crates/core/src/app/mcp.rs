//! Transport-agnostic Model Context Protocol (MCP) server generated directly
//! from [`CommandCatalog`] and executed in-process with zero subprocesses.

use std::{
    fmt,
    io::{self, BufRead, Error as IoError, Write},
    marker::PhantomData,
};

use anyhow::Result;
use clap::{Command, CommandFactory, Parser};
use serde_json::{Map, Value, json};

#[cfg(feature = "skill")]
use crate::catalog::skill::SkillDoc;
use crate::{
    app::InputConflicts,
    catalog::{CommandCatalog, CommandEntry, required_names},
    format::Formats,
    render::RenderOptions,
    view::Respond,
};

mod dispatch;
#[cfg(feature = "mcp-unixd")]
pub mod unixd;
#[cfg(feature = "mcp-unixd")]
pub(crate) mod unixd_cli;
#[cfg(feature = "mcp-unixd")]
mod unixd_service;

/// MCP protocol version advertised by [`McpServer`].
pub const PROTOCOL_VERSION: &str = "2025-06-18";

/// Default maximum serialized response size in bytes (4 MiB).
pub const DEFAULT_MAX_RESPONSE_BYTES: usize = 4 * 1024 * 1024;

const ERR_PARSE: i64 = -32700;
const ERR_INVALID_REQUEST: i64 = -32600;
const ERR_METHOD_NOT_FOUND: i64 = -32601;
const ERR_INVALID_PARAMS: i64 = -32602;
const ERR_INTERNAL: i64 = -32603;
const ERR_RESOURCE_NOT_FOUND: i64 = -32002;

/// Policy controlling tool naming, response sizing, and read-only resource
/// registration on [`McpServer`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct McpPolicy {
    /// Optional prefix prepended to every MCP tool name as `<prefix>_<tool>`.
    pub tool_prefix: Option<String>,
    /// Maximum serialized bytes allowed for a `tools/call` result (`0` disables
    /// the cap).
    pub max_response_bytes: usize,
    /// Whether read-only commands opted in via
    /// [`CommandMeta::as_resource`](crate::catalog::CommandMeta::as_resource)
    /// are exposed as MCP resources.
    pub expose_read_only_resources: bool,
}

impl Default for McpPolicy {
    fn default() -> Self {
        Self::new()
    }
}

impl McpPolicy {
    /// Default policy: no tool prefix, 4 MiB response cap, read-only resources
    /// enabled.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            tool_prefix: None,
            max_response_bytes: DEFAULT_MAX_RESPONSE_BYTES,
            expose_read_only_resources: true,
        }
    }

    /// Prepend `prefix` followed by `_` to every exposed MCP tool name.
    #[must_use]
    pub fn tool_prefix(mut self, prefix: impl Into<String>) -> Self {
        self.tool_prefix = Some(prefix.into());
        self
    }

    /// Set the maximum serialized response bytes for `tools/call` (`0` disables
    /// the limit).
    #[must_use]
    pub const fn max_response_bytes(mut self, bytes: usize) -> Self {
        self.max_response_bytes = bytes;
        self
    }

    /// Disable exposure of command-backed read-only resources (`catalog` and
    /// `skill` resources stay available).
    #[must_use]
    pub const fn without_read_only_resources(mut self) -> Self {
        self.expose_read_only_resources = false;
        self
    }

    pub(crate) fn format_tool_name(&self, base: &str) -> String {
        match &self.tool_prefix {
            Some(prefix) if !prefix.is_empty() => format!("{prefix}_{base}"),
            _ => base.to_owned(),
        }
    }
}

/// Output produced by handling one JSON-RPC message.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct McpResponse {
    /// JSON-RPC response frame (`None` for notifications).
    pub response: Option<Value>,
    /// Out-of-band JSON-RPC notifications emitted while executing the request
    /// (for example `notifications/progress`).
    pub notifications: Vec<Value>,
}

/// Transport-agnostic MCP server wired to a CLI's [`CommandCatalog`] and
/// handler.
pub struct McpServer<C, F, T> {
    pub(super) bin: String,
    pub(super) command: Command,
    pub(super) formats: Formats,
    pub(super) input_conflicts: InputConflicts,
    pub(super) render_options: RenderOptions,
    pub(super) catalog: CommandCatalog,
    pub(super) policy: McpPolicy,
    #[cfg(feature = "skill")]
    pub(super) skill_doc: SkillDoc,
    pub(super) execute: F,
    marker: PhantomData<fn(C) -> T>,
}

impl<C, F, T> fmt::Debug for McpServer<C, F, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("McpServer")
            .field("bin", &self.bin)
            .field("policy", &self.policy)
            .finish_non_exhaustive()
    }
}

#[bok::builder]
impl<C, F, T> McpServer<C, F, T>
where
    C: Parser + CommandFactory,
    F: Fn(C) -> Result<T>,
    T: Respond,
{
    #[builder(vis = pub(crate))]
    pub(crate) fn new(
        bin: String,
        command: Command,
        formats: Formats,
        input_conflicts: InputConflicts,
        render_options: &RenderOptions,
        catalog: CommandCatalog,
        policy: McpPolicy,
        execute: F,
    ) -> Self {
        Self {
            bin,
            command,
            formats,
            input_conflicts,
            render_options: *render_options,
            catalog,
            policy,
            #[cfg(feature = "skill")]
            skill_doc: SkillDoc::default(),
            execute,
            marker: PhantomData,
        }
    }
}

impl<C, F, T> McpServer<C, F, T>
where
    C: Parser + CommandFactory,
    F: Fn(C) -> Result<T>,
    T: Respond,
{
    #[cfg(feature = "skill")]
    pub(crate) fn with_skill_doc(mut self, skill_doc: SkillDoc) -> Self {
        self.skill_doc = skill_doc;
        self
    }

    /// The single-source command catalog backing this server.
    #[must_use]
    pub const fn catalog(&self) -> &CommandCatalog {
        &self.catalog
    }

    /// The active MCP policy.
    #[must_use]
    pub const fn policy(&self) -> &McpPolicy {
        &self.policy
    }

    /// Handle one decoded JSON-RPC 2.0 request or notification.
    #[must_use]
    pub fn handle_message(&self, request: &Value) -> McpResponse {
        let Some(object) = request.as_object() else {
            return McpResponse {
                response: Some(rpc_error(
                    &Value::Null,
                    ERR_INVALID_REQUEST,
                    "JSON-RPC message must be an object",
                )),
                notifications: Vec::new(),
            };
        };
        match (
            object.get("id"),
            object.get("method").and_then(Value::as_str),
        ) {
            (None, Some(_) | None) => McpResponse {
                response: None,
                notifications: Vec::new(),
            },
            (Some(id), None) => McpResponse {
                response: Some(rpc_error(
                    id,
                    ERR_INVALID_REQUEST,
                    "missing string `method` field",
                )),
                notifications: Vec::new(),
            },
            (Some(id), Some(method)) => {
                let params = object.get("params");
                let mut notifications = Vec::new();
                let result = match method {
                    "initialize" => Ok(self.handle_initialize()),
                    "ping" => Ok(json!({})),
                    "tools/list" => Ok(self.handle_tools_list()),
                    "tools/call" => self.handle_tools_call(params, &mut notifications),
                    "resources/list" => Ok(self.handle_resources_list()),
                    "resources/read" => self.handle_resources_read(params),
                    other => Err((ERR_METHOD_NOT_FOUND, format!("unknown method `{other}`"))),
                };
                let response = match result {
                    Ok(payload) => rpc_result(id, &payload),
                    Err((code, message)) => rpc_error(id, code, &message),
                };
                McpResponse {
                    response: Some(response),
                    notifications,
                }
            }
        }
    }

    /// Serve newline-delimited JSON-RPC messages from `reader` to `writer`,
    /// exiting cleanly when `reader` reaches EOF.
    ///
    /// # Errors
    ///
    /// Returns an [`io::Error`] if reading or writing the stream fails.
    pub fn serve_reader_writer<R: BufRead, W: Write>(
        &self,
        mut reader: R,
        mut writer: W,
    ) -> io::Result<()> {
        let mut line = String::new();
        loop {
            line.clear();
            let read = reader.read_line(&mut line)?;
            if read == 0 {
                return Ok(());
            }
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let outcome = match serde_json::from_str::<Value>(trimmed) {
                Ok(message) => self.handle_message(&message),
                Err(error) => McpResponse {
                    response: Some(rpc_error(
                        &Value::Null,
                        ERR_PARSE,
                        &format!("invalid JSON: {error}"),
                    )),
                    notifications: Vec::new(),
                },
            };
            for note in outcome.notifications {
                let encoded = serde_json::to_string(&note)
                    .map_err(|error| IoError::other(error.to_string()))?;
                writeln!(writer, "{encoded}")?;
            }
            if let Some(response) = outcome.response {
                let encoded = serde_json::to_string(&response)
                    .map_err(|error| IoError::other(error.to_string()))?;
                writeln!(writer, "{encoded}")?;
                writer.flush()?;
            }
        }
    }

    /// Serve newline-delimited JSON-RPC over process `stdin` and `stdout`.
    ///
    /// # Errors
    ///
    /// Returns an [`io::Error`] if reading `stdin` or writing `stdout` fails.
    pub fn serve_stdio(&self) -> io::Result<()> {
        self.serve_reader_writer(io::stdin().lock(), io::stdout().lock())
    }

    fn handle_initialize(&self) -> Value {
        let version = self.catalog.version.as_deref().unwrap_or("0.0.0");
        json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {
                "tools": {},
                "resources": {},
            },
            "serverInfo": {
                "name": self.bin,
                "version": version,
            },
        })
    }

    fn handle_tools_list(&self) -> Value {
        let tools: Vec<Value> = self
            .catalog
            .mcp_tools()
            .map(|entry| {
                let mut tool = Map::new();
                tool.insert(
                    "name".to_owned(),
                    Value::String(self.policy.format_tool_name(&entry.mcp_name)),
                );
                let description = entry
                    .long_about
                    .as_deref()
                    .or(entry.about.as_deref())
                    .map_or_else(|| entry.invocation(&self.bin), str::to_owned);
                tool.insert("description".to_owned(), Value::String(description));
                tool.insert("inputSchema".to_owned(), entry.input_schema.clone());
                if let Some(output_schema) = &entry.output_schema {
                    tool.insert("outputSchema".to_owned(), output_schema.clone());
                }
                tool.insert(
                    "annotations".to_owned(),
                    json!({
                        "readOnlyHint": entry.hints.read_only,
                        "destructiveHint": entry.hints.destructive,
                        "idempotentHint": entry.hints.idempotent,
                        "openWorldHint": entry.hints.open_world,
                    }),
                );
                Value::Object(tool)
            })
            .collect();
        json!({ "tools": tools })
    }

    fn handle_tools_call(
        &self,
        params: Option<&Value>,
        notifications: &mut Vec<Value>,
    ) -> Result<Value, (i64, String)> {
        let params = params.and_then(Value::as_object).ok_or_else(|| {
            (
                ERR_INVALID_PARAMS,
                "tools/call requires a params object".to_owned(),
            )
        })?;
        let name = params.get("name").and_then(Value::as_str).ok_or_else(|| {
            (
                ERR_INVALID_PARAMS,
                "tools/call requires string `name`".to_owned(),
            )
        })?;
        let entry = self
            .catalog
            .mcp_tools()
            .find(|entry| self.policy.format_tool_name(&entry.mcp_name) == name)
            .ok_or_else(|| (ERR_INVALID_PARAMS, format!("unknown tool `{name}`")))?;
        let arguments = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| Value::Object(Map::new()));
        let progress_token = params
            .get("_meta")
            .and_then(Value::as_object)
            .and_then(|meta| meta.get("progressToken"))
            .cloned();
        Ok(self.dispatch_tool(entry, &arguments, progress_token.as_ref(), notifications))
    }

    fn handle_resources_list(&self) -> Value {
        let mut resources = vec![json!({
            "uri": self.resource_uri("catalog"),
            "name": "catalog",
            "description": "Single-source JSON command catalog",
            "mimeType": "application/json",
        })];
        #[cfg(feature = "skill")]
        {
            resources.push(json!({
                "uri": self.resource_uri("skill"),
                "name": "skill",
                "description": "Progressive agent skill guide",
                "mimeType": "text/markdown",
            }));
            for topic in self.skill_doc.topics() {
                resources.push(json!({
                    "uri": self.resource_uri(&format!("skill/{}", topic.slug)),
                    "name": format!("skill_{}", topic.slug),
                    "description": topic.summary,
                    "mimeType": "text/markdown",
                }));
            }
        }
        if self.policy.expose_read_only_resources {
            for entry in self.resource_commands() {
                let suffix = entry.path.join("/");
                let description = entry
                    .about
                    .as_deref()
                    .map_or_else(|| entry.invocation(&self.bin), str::to_owned);
                resources.push(json!({
                    "uri": self.resource_uri(&suffix),
                    "name": entry.mcp_name,
                    "description": description,
                    "mimeType": "application/json",
                }));
            }
        }
        json!({ "resources": resources })
    }

    fn handle_resources_read(&self, params: Option<&Value>) -> Result<Value, (i64, String)> {
        let uri = params
            .and_then(Value::as_object)
            .and_then(|obj| obj.get("uri"))
            .and_then(Value::as_str)
            .ok_or_else(|| {
                (
                    ERR_INVALID_PARAMS,
                    "resources/read requires string `uri`".to_owned(),
                )
            })?;
        let prefix = format!("ctl://{}/", self.bin);
        let suffix = uri
            .strip_prefix(&prefix)
            .ok_or_else(|| (ERR_RESOURCE_NOT_FOUND, format!("unknown resource `{uri}`")))?;
        match suffix {
            "catalog" => {
                let text = serde_json::to_string_pretty(&self.catalog.for_mcp())
                    .map_err(|error| (ERR_INTERNAL, error.to_string()))?;
                Ok(resource_contents(uri, "application/json", &text))
            }
            #[cfg(feature = "skill")]
            "skill" => {
                let text = self
                    .skill_doc
                    .render_guide_with_frontmatter(&self.catalog.for_mcp());
                Ok(resource_contents(uri, "text/markdown", &text))
            }
            other => {
                #[cfg(feature = "skill")]
                if let Some(text) = other
                    .strip_prefix("skill/")
                    .and_then(|slug| self.skill_doc.render_topic(&self.catalog.for_mcp(), slug))
                {
                    return Ok(resource_contents(uri, "text/markdown", &text));
                }
                self.read_command_resource(uri, other)
            }
        }
    }

    fn read_command_resource(&self, uri: &str, suffix: &str) -> Result<Value, (i64, String)> {
        let entry = self
            .policy
            .expose_read_only_resources
            .then(|| {
                self.resource_commands()
                    .find(|entry| entry.path.join("/") == suffix)
            })
            .flatten()
            .ok_or_else(|| (ERR_RESOURCE_NOT_FOUND, format!("unknown resource `{uri}`")))?;
        let text = self.dispatch_resource(entry)?;
        Ok(resource_contents(uri, "application/json", &text))
    }

    fn resource_uri(&self, suffix: &str) -> String {
        format!("ctl://{}/{suffix}", self.bin)
    }

    fn resource_commands(&self) -> impl Iterator<Item = &CommandEntry> {
        self.catalog.mcp_tools().filter(|entry| {
            entry.as_resource
                && entry.hints.read_only
                && !entry.path.is_empty()
                && !is_reserved_resource_path(&entry.path)
                && required_names(&entry.input_schema).is_empty()
        })
    }
}

fn is_reserved_resource_path(path: &[String]) -> bool {
    matches!(path, [single] if single == "catalog" || single == "skill")
}

fn resource_contents(uri: &str, mime: &str, text: &str) -> Value {
    json!({
        "contents": [{
            "uri": uri,
            "mimeType": mime,
            "text": text,
        }],
    })
}

fn rpc_result(id: &Value, result: &Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    })
}

fn rpc_error(id: &Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message,
        },
    })
}
