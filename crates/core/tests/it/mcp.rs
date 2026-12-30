//! Zero-subprocess integration tests for `ctl-core`'s transport-agnostic MCP
//! server (`feature = "mcp"`).
use std::{io::Cursor, num::NonZeroU8};

use anyhow::Error as AnyhowError;
use clap::{Args, ValueEnum};
use ctl_core::{
    catalog::{CommandHints, CommandMeta},
    mcp::{McpPolicy, PROTOCOL_VERSION},
    prelude::*,
    view::{Records, Reply},
};
use serde::Serialize;
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum, Serialize)]
#[serde(rename_all = "snake_case")]
enum Mode {
    Fast,
    Full,
}

#[derive(Parser)]
#[command(version = "0.9.0", about = "Demo MCP CLI")]
struct DemoCli {
    #[command(flatten)]
    output: OutputArgs,
    #[command(subcommand)]
    command: DemoCommand,
}

#[derive(Subcommand)]
enum DemoCommand {
    /// Read current status.
    Status,
    /// Manage tasks.
    Task {
        #[command(subcommand)]
        action: TaskCommand,
    },
    /// Stream progress events.
    Stream {
        /// Number of ticks to emit.
        #[arg(long, default_value_t = 2)]
        count: usize,
    },
    /// Hidden command never exposed to MCP.
    #[command(hide = true)]
    Secret,
}

#[derive(Subcommand)]
enum TaskCommand {
    /// Create a named task.
    Create(CreatedEntry),
}

#[derive(Serialize)]
struct StatusReport {
    healthy: bool,
    #[serde(rename = "items")]
    entries: usize,
}

impl Present for StatusReport {
    fn present(&self) -> Document {
        Document::new().fields(
            Fields::new()
                .row("healthy", self.healthy.to_string())
                .row("items", self.entries.to_string()),
        )
    }
}

#[derive(Args, Serialize)]
struct CreatedEntry {
    /// Task title.
    #[arg(long)]
    title: String,
    /// Execution mode.
    #[arg(long, value_enum, default_value_t = Mode::Fast)]
    mode: Mode,
    /// Optional tag list.
    #[arg(id = "tag", long = "tag")]
    tags: Vec<String>,
}

impl Present for CreatedEntry {
    fn present(&self) -> Document {
        Document::new().fields(
            Fields::new()
                .row("title", self.title.clone())
                .row("tags", self.tags.join(",")),
        )
    }
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum StreamEvent {
    Started { total: usize },
    Tick { step: usize },
}

impl Present for StreamEvent {
    fn present(&self) -> Document {
        match self {
            Self::Started { total } => Document::new().paragraph(format!("starting {total} ticks")),
            Self::Tick { step } => {
                Document::new().table(Table::new(["step"]).row([step.to_string()]))
            }
        }
    }
}

fn handle(cli: DemoCli) -> anyhow::Result<Reply<'static>> {
    match cli.command {
        DemoCommand::Status => Ok(Reply::single(StatusReport {
            healthy: true,
            entries: 4,
        })),
        DemoCommand::Task {
            action: TaskCommand::Create(entry),
        } => {
            if entry.title == "duplicate" {
                let code = NonZeroU8::MIN.saturating_add(2);
                return Err(AnyhowError::new(
                    CommandError::new("task `duplicate` already exists")
                        .code("conflict")
                        .exit_code(code),
                ));
            }
            Ok(Reply::single(entry))
        }
        DemoCommand::Stream { count } => {
            let records = Records::new(
                StreamEvent::Started { total: count },
                (1..=count).map(|step| Ok(StreamEvent::Tick { step })),
            );
            Ok(Reply::from(records))
        }
        DemoCommand::Secret => Ok(Reply::single(StatusReport {
            healthy: false,
            entries: 0,
        })),
    }
}

fn demo_app() -> App<DemoCli> {
    App::<DemoCli>::new("demo")
        .view(|cli| cli.output.view())
        .command_meta(
            CommandMeta::new(["status"])
                .hints(CommandHints::new().read_only().idempotent())
                .as_resource(),
        )
        .command_meta(
            CommandMeta::new(["task", "create"])
                .hints(CommandHints::new().destructive())
                .output_schema(json!({ "type": "object" })),
        )
}

#[test]
fn initialize_ping_and_tools_list_reflect_catalog_and_policy() {
    let server = demo_app()
        .mcp_policy(McpPolicy::new().tool_prefix("vsh"))
        .mcp_server(handle);

    let init = server.handle_message(&json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {},
    }));
    let resp = init.response.expect("initialize returns response");
    assert_eq!(
        resp["result"]["protocolVersion"], PROTOCOL_VERSION,
        "initialize advertises protocol version"
    );
    assert_eq!(
        resp["result"]["serverInfo"]["name"], "demo",
        "serverInfo reports binary name"
    );
    assert_eq!(
        resp["result"]["serverInfo"]["version"], "0.9.0",
        "serverInfo reports Clap version"
    );

    let noted = server.handle_message(&json!({
        "jsonrpc": "2.0",
        "method": "notifications/initialized",
    }));
    assert!(
        noted.response.is_none(),
        "notifications emit no JSON-RPC response"
    );

    let ping = server.handle_message(&json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "ping",
    }));
    assert_eq!(
        ping.response.expect("ping response")["result"],
        json!({}),
        "ping returns empty object"
    );

    let listed = server
        .handle_message(&json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/list",
        }))
        .response
        .expect("tools/list response");
    let tools = listed["result"]["tools"].as_array().expect("tools array");
    let names: Vec<&str> = tools
        .iter()
        .map(|tool| tool["name"].as_str().expect("tool name"))
        .collect();
    assert_eq!(
        names,
        vec!["vsh_status", "vsh_task_create", "vsh_stream"],
        "tool names apply prefix and omit hidden commands"
    );
    let create = tools
        .iter()
        .find(|tool| tool["name"] == "vsh_task_create")
        .expect("vsh_task_create present");
    assert_eq!(
        create["annotations"]["destructiveHint"], true,
        "CommandHints map to MCP annotations"
    );
    assert_eq!(
        create["inputSchema"]["required"],
        json!(["title"]),
        "inputSchema flows from CommandCatalog"
    );
    assert_eq!(
        create["outputSchema"],
        json!({ "type": "object" }),
        "outputSchema flows from CommandMeta"
    );
}

#[test]
fn tools_call_dispatches_in_process_for_success_validation_and_command_error() {
    let server = demo_app().mcp_server(handle);

    let ok = server
        .handle_message(&json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "tools/call",
            "params": {
                "name": "task_create",
                "arguments": {
                    "title": "ship",
                    "mode": "full",
                    "tag": ["alpha", "beta"],
                },
            },
        }))
        .response
        .expect("tools/call success response");
    assert_eq!(ok["result"]["isError"], false, "success has isError false");
    assert_eq!(
        ok["result"]["structuredContent"],
        json!({
            "title": "ship",
            "mode": "full",
            "tags": ["alpha", "beta"],
        }),
        "structuredContent carries serialized domain value"
    );
    let text = ok["result"]["content"][0]["text"]
        .as_str()
        .expect("plain text block");
    assert_eq!(
        (text.contains("ship"), text.contains('\u{1b}')),
        (true, false),
        "text block renders Present without ANSI escapes"
    );

    let bad_key = server
        .handle_message(&json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "tools/call",
            "params": {
                "name": "task_create",
                "arguments": {
                    "title": "ship",
                    "bogus": 1,
                },
            },
        }))
        .response
        .expect("validation error response");
    assert_eq!(
        bad_key["result"]["isError"], true,
        "unknown key returns tool isError true"
    );
    assert_eq!(
        bad_key["result"]["structuredContent"]["kind"], "usage",
        "validation error reports kind usage"
    );
    assert!(
        !bad_key["result"]["structuredContent"]["problems"]
            .as_array()
            .expect("problems array")
            .is_empty(),
        "unknown key populates ErrorBody.problems"
    );

    let conflict = server
        .handle_message(&json!({
            "jsonrpc": "2.0",
            "id": 12,
            "method": "tools/call",
            "params": {
                "name": "task_create",
                "arguments": { "title": "duplicate" },
            },
        }))
        .response
        .expect("handler error response");
    assert_eq!(
        conflict["result"]["isError"], true,
        "handler CommandError returns isError true"
    );
    assert_eq!(
        conflict["result"]["structuredContent"]["kind"], "conflict",
        "handler CommandError preserves kind"
    );
}

#[test]
fn tools_call_streams_progress_notifications_and_enforces_response_cap() {
    let server = demo_app().mcp_server(handle);
    let outcome = server.handle_message(&json!({
        "jsonrpc": "2.0",
        "id": 20,
        "method": "tools/call",
        "params": {
            "name": "stream",
            "arguments": { "count": 2 },
            "_meta": { "progressToken": "tok-42" },
        },
    }));
    assert_eq!(
        outcome.notifications.len(),
        3,
        "header plus two ticks emit three progress notifications"
    );
    assert_eq!(
        outcome.notifications[0]["method"], "notifications/progress",
        "notification uses MCP progress method"
    );
    assert_eq!(
        outcome.notifications[2]["params"],
        json!({ "progressToken": "tok-42", "progress": 3 }),
        "final progress notification carries token and count"
    );
    let resp = outcome.response.expect("stream response");
    assert_eq!(
        resp["result"]["structuredContent"]
            .as_array()
            .expect("records array")
            .len(),
        3,
        "structuredContent holds collected records"
    );

    let capped = demo_app()
        .mcp_policy(McpPolicy::new().max_response_bytes(32))
        .mcp_server(handle);
    let too_big = capped
        .handle_message(&json!({
            "jsonrpc": "2.0",
            "id": 21,
            "method": "tools/call",
            "params": { "name": "status", "arguments": {} },
        }))
        .response
        .expect("capped response");
    assert_eq!(
        too_big["result"]["isError"], true,
        "oversized payload returns isError true"
    );
    assert_eq!(
        too_big["result"]["structuredContent"]["kind"], "response_too_large",
        "oversized payload reports response_too_large kind"
    );

    let unbounded = demo_app()
        .mcp_policy(McpPolicy::new().max_response_bytes(128))
        .mcp_server(|cli: DemoCli| match cli.command {
            DemoCommand::Stream { count: _ } => Ok(Reply::from(Records::new(
                StreamEvent::Started { total: usize::MAX },
                (1usize..).map(|step| Ok(StreamEvent::Tick { step })),
            ))),
            other @ (DemoCommand::Status
            | DemoCommand::Task { action: _ }
            | DemoCommand::Secret) => handle(DemoCli {
                output: cli.output,
                command: other,
            }),
        });
    let aborted = unbounded.handle_message(&json!({
        "jsonrpc": "2.0",
        "id": 22,
        "method": "tools/call",
        "params": {
            "name": "stream",
            "arguments": {},
            "_meta": { "progressToken": "tok-unbounded" },
        },
    }));
    assert!(
        aborted.notifications.is_empty(),
        "aborted oversized stream emits no stale progress notifications"
    );
    let aborted_resp = aborted.response.expect("aborted stream response");
    assert_eq!(
        aborted_resp["result"]["isError"], true,
        "unbounded stream aborts early with isError true"
    );
    assert_eq!(
        aborted_resp["result"]["structuredContent"]["kind"], "response_too_large",
        "unbounded stream reports response_too_large kind"
    );
}

#[test]
fn resources_list_and_read_execute_in_process_and_filter_catalog() {
    let server = demo_app().mcp_server(handle);

    let list = server
        .handle_message(&json!({
            "jsonrpc": "2.0",
            "id": 30,
            "method": "resources/list",
        }))
        .response
        .expect("resources/list response");
    let uris: Vec<&str> = list["result"]["resources"]
        .as_array()
        .expect("resources array")
        .iter()
        .map(|item| item["uri"].as_str().expect("uri string"))
        .collect();
    let expected_uris = vec![
        "ctl://demo/catalog",
        #[cfg(feature = "skill")]
        "ctl://demo/skill",
        "ctl://demo/status",
    ];
    assert_eq!(
        uris, expected_uris,
        "resources/list returns catalog, optional skill, and opted-in read-only resources"
    );

    let catalog_res = server
        .handle_message(&json!({
            "jsonrpc": "2.0",
            "id": 33,
            "method": "resources/read",
            "params": { "uri": "ctl://demo/catalog" },
        }))
        .response
        .expect("resources/read catalog response");
    let catalog_body: Value = serde_json::from_str(
        catalog_res["result"]["contents"][0]["text"]
            .as_str()
            .expect("catalog text"),
    )
    .expect("catalog JSON parses");
    let catalog_tools: Vec<&str> = catalog_body["commands"]
        .as_array()
        .expect("commands array")
        .iter()
        .map(|entry| entry["mcp_name"].as_str().expect("mcp_name string"))
        .collect();
    assert_eq!(
        catalog_tools,
        vec!["status", "task_create", "stream"],
        "catalog resource excludes hidden and non-MCP commands"
    );

    let status_res = server
        .handle_message(&json!({
            "jsonrpc": "2.0",
            "id": 31,
            "method": "resources/read",
            "params": { "uri": "ctl://demo/status" },
        }))
        .response
        .expect("resources/read status response");
    let body: Value = serde_json::from_str(
        status_res["result"]["contents"][0]["text"]
            .as_str()
            .expect("resource text"),
    )
    .expect("resource JSON parses");
    assert_eq!(
        body,
        json!({ "healthy": true, "items": 4 }),
        "read-only command resource executes in-process"
    );

    let missing = server
        .handle_message(&json!({
            "jsonrpc": "2.0",
            "id": 32,
            "method": "resources/read",
            "params": { "uri": "ctl://demo/unknown" },
        }))
        .response
        .expect("unknown resource response");
    assert_eq!(
        missing["error"]["code"], -32002,
        "unknown resource returns -32002"
    );
}

#[test]
fn stdio_framing_handles_requests_notifications_and_parse_errors() {
    let server = demo_app().mcp_server(handle);
    let mut input = String::new();
    input.push_str(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#);
    input.push('\n');
    input.push_str(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    input.push('\n');
    input.push_str("{not-json");
    input.push('\n');

    let mut output = Vec::new();
    server
        .serve_reader_writer(Cursor::new(input.as_bytes()), &mut output)
        .expect("serve_reader_writer exits cleanly on EOF");
    let lines: Vec<Value> = String::from_utf8(output)
        .expect("valid UTF-8 frames")
        .lines()
        .map(|line| serde_json::from_str(line).expect("valid JSON line"))
        .collect();
    assert_eq!(
        lines.len(),
        2,
        "ping and parse error emit two response frames; notification emits none"
    );
    assert_eq!(lines[0]["id"], 1, "first frame answers ping");
    assert_eq!(
        lines[1]["error"]["code"], -32700,
        "invalid JSON line returns -32700 parse error"
    );
}

#[cfg(feature = "skill")]
#[test]
fn skill_resource_excludes_hide_from_mcp_commands() {
    use ctl_core::catalog::{
        Exposure,
        skill::{SkillDescription, SkillDoc},
    };

    const DESCRIPTION: &str = "Operate demo resources through MCP.";

    let server = App::<DemoCli>::new("demo")
        .view(|cli| cli.output.view())
        .command_meta(CommandMeta::new(["stream"]).expose(Exposure::all().hide_from_mcp()))
        .skill(SkillDoc::new().description(SkillDescription::from_static(DESCRIPTION)))
        .mcp_server(handle);
    let skill_res = server
        .handle_message(&json!({
            "jsonrpc": "2.0",
            "id": 40,
            "method": "resources/read",
            "params": { "uri": "ctl://demo/skill" },
        }))
        .response
        .expect("resources/read skill response");
    let text = skill_res["result"]["contents"][0]["text"]
        .as_str()
        .expect("skill markdown text");
    assert!(
        text.starts_with("---\n"),
        "MCP skill resource includes YAML frontmatter"
    );
    assert_eq!(
        text.matches(DESCRIPTION).count(),
        1,
        "MCP skill resource includes authored description once in frontmatter"
    );
    let listed_commands: Vec<&str> = text
        .lines()
        .filter_map(|line| line.strip_prefix("| `")?.split('`').next())
        .filter(|cell| cell.starts_with("demo "))
        .collect();
    assert_eq!(
        listed_commands,
        vec!["demo status", "demo task create"],
        "MCP skill resource lists only MCP-visible commands"
    );
}

#[test]
fn stream_failure_and_envelope_cap_clear_queued_progress_notifications() {
    let failing = demo_app().mcp_server(|cli: DemoCli| match cli.command {
        DemoCommand::Stream { count: _ } => Ok(Reply::from(Records::new(
            StreamEvent::Started { total: 2 },
            [
                Ok(StreamEvent::Tick { step: 1 }),
                Err(AnyhowError::msg("stream interrupted")),
            ]
            .into_iter(),
        ))),
        other @ (DemoCommand::Status | DemoCommand::Task { action: _ } | DemoCommand::Secret) => {
            handle(DemoCli {
                output: cli.output,
                command: other,
            })
        }
    });
    let failed = failing.handle_message(&json!({
        "jsonrpc": "2.0",
        "id": 41,
        "method": "tools/call",
        "params": {
            "name": "stream",
            "arguments": {},
            "_meta": { "progressToken": "tok-fail" },
        },
    }));
    assert!(
        failed.notifications.is_empty(),
        "failed stream clears queued progress notifications"
    );
    let failed_resp = failed.response.expect("failed stream response");
    assert_eq!(
        failed_resp["result"]["isError"], true,
        "failed stream returns isError true"
    );

    let envelope_capped = demo_app()
        .mcp_policy(McpPolicy::new().max_response_bytes(90))
        .mcp_server(handle);
    let capped = envelope_capped.handle_message(&json!({
        "jsonrpc": "2.0",
        "id": 42,
        "method": "tools/call",
        "params": {
            "name": "stream",
            "arguments": { "count": 0 },
            "_meta": { "progressToken": "tok-cap" },
        },
    }));
    assert!(
        capped.notifications.is_empty(),
        "envelope response cap clears queued progress notifications"
    );
    let capped_resp = capped.response.expect("capped stream response");
    assert_eq!(
        capped_resp["result"]["isError"], true,
        "envelope-capped response returns isError true"
    );
    assert_eq!(
        capped_resp["result"]["structuredContent"]["kind"], "response_too_large",
        "envelope-capped response reports response_too_large kind"
    );
}

#[derive(Parser)]
#[command(version = "0.1.0", about = "Reserved URI CLI")]
struct ReservedCli {
    #[command(flatten)]
    output: OutputArgs,
    #[command(subcommand)]
    command: ReservedCommand,
}

#[derive(Subcommand)]
enum ReservedCommand {
    /// Read catalog command.
    Catalog,
    /// Read skill command.
    Skill,
}

#[test]
fn reserved_catalog_and_skill_resource_uris_do_not_collide() {
    let server = App::<ReservedCli>::new("reserved")
        .view(|cli| cli.output.view())
        .command_meta(
            CommandMeta::new(["catalog"])
                .hints(CommandHints::new().read_only())
                .as_resource(),
        )
        .command_meta(
            CommandMeta::new(["skill"])
                .hints(CommandHints::new().read_only())
                .as_resource(),
        )
        .mcp_server(|cli: ReservedCli| match cli.command {
            ReservedCommand::Catalog | ReservedCommand::Skill => Ok(Reply::single(StatusReport {
                healthy: true,
                entries: 1,
            })),
        });
    let list = server
        .handle_message(&json!({
            "jsonrpc": "2.0",
            "id": 43,
            "method": "resources/list",
        }))
        .response
        .expect("resources/list response");
    let uris: Vec<&str> = list["result"]["resources"]
        .as_array()
        .expect("resources array")
        .iter()
        .map(|item| item["uri"].as_str().expect("uri string"))
        .collect();
    assert_eq!(
        uris.iter()
            .filter(|&&uri| uri == "ctl://reserved/catalog")
            .count(),
        1,
        "built-in catalog URI is not duplicated by a `catalog` command resource"
    );
    let expected_skill_count = usize::from(cfg!(feature = "skill"));
    assert_eq!(
        uris.iter()
            .filter(|&&uri| uri == "ctl://reserved/skill")
            .count(),
        expected_skill_count,
        "built-in skill URI is not duplicated by a `skill` command resource"
    );
}
