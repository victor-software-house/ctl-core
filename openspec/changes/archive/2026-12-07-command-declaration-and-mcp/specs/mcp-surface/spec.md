# Transport-agnostic MCP surface

## Purpose

Define automatic MCP tool, resource, error, and progress generation from `CommandCatalog` under the opt-in `mcp` feature.

## ADDED Requirements

### Requirement: MCP tools derived directly from CommandCatalog

When feature `mcp` is enabled, `McpServer` SHALL expose every command with `expose.mcp == true` as an MCP tool whose `inputSchema` matches `App::input_schema` and whose annotations match `CommandHints`.
Built-in meta verbs (`help`, `completion`, `describe`, `skill`, `mcp`) SHALL default to `expose.mcp = false`.

#### Scenario: Tool listing excludes meta verbs and carries annotations

- **WHEN** an MCP client calls `tools/list` on an `App` with `status` (`read_only = true`) and `describe`
- **THEN** `status` appears with `readOnlyHint: true` and `describe` is omitted

### Requirement: In-process typed dispatch with structured errors

On `tools/call`, `McpServer` SHALL validate arguments through `ctl-core`'s `input-document` path, execute the `App` handler in-process without spawning a subprocess, and return `structuredContent` alongside plain `Present` text (`ColorMode::Never`).
Handler and validation failures SHALL return `isError: true` with `ErrorBody` in `structuredContent`.

#### Scenario: Validation error returns structured ErrorBody without exiting the server

- **WHEN** an MCP client invokes `tools/call` with an unknown input key `bogus`
- **THEN** the server returns `isError: true` with `ErrorBody.kind == "usage"` and keeps accepting later requests

### Requirement: Catalog and skill resources

`McpServer` SHALL expose `ctl://<tool>/catalog` (`application/json`) and, when feature `skill` is enabled, `ctl://<tool>/skill` (`text/markdown`) through `resources/list` and `resources/read`.

#### Scenario: Client reads tool catalog resource

- **WHEN** an MCP client calls `resources/read` for `ctl://example/catalog`
- **THEN** the server returns the same JSON document emitted by `example describe --format json`
