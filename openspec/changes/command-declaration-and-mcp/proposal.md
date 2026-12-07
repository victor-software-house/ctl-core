# Proposal

## Motivation

Every CLI built on `ctl-core` declares its commands once with Clap, yet callers and agents still maintain separate copies of the same command surface:

1. [`App::input_schema`][input-schema] ([CTC-070][ledger]) gives one command's input JSON Schema, while no built-in command emits the full command catalog (`describe`) with input schemas, optional output schemas, side-effect hints, and exit codes.
2. Agent skills (`SKILL.md`) for each `ctl` binary are written by hand and drift whenever flags, subcommands, or defaults change.
3. Adding Model Context Protocol (MCP) tools to a `ctl` CLI requires hand-wiring duplicate tool names, JSON Schemas, error envelopes, and transport plumbing, and spawning one stdio MCP server per agent session multiplies resident processes and caches.

This change belongs to [CTC-076][ledger].

## Changes

1. Add a single-source `CommandCatalog` derived from `App`'s Clap tree plus optional per-command `CommandMeta` (read-only, destructive, idempotent, output schema, examples, and MCP visibility) so `--help`, `--usage-spec`, `describe`, `skill`, and MCP tools read the same model.
2. Add built-in `describe` (`--format json|pretty`, optional command path) and opt-in `skill` (feature `skill`) verbs rendered from `CommandCatalog`.
3. Add an opt-in `mcp` feature generating transport-agnostic MCP tools, resources, and structured error/progress envelopes directly from `CommandCatalog` and `App`'s typed handlers, reusing [CTC-043][ledger] (`input-document`), [CTC-063][ledger] (`stream-records`), [CTC-067][ledger] (`structured-errors`), and [CTC-070][ledger] (`input-schema`).
4. Add an opt-in `mcp-unixd` feature wiring `<cli> mcp` to the single-daemon `unixd-mcp` socket topology ([`UXD-012`][unixd-pr94]): one socket-activated daemon per tool, one shared local loopback Streamable HTTP router, and a stateless stdio-to-UDS bridge by default.

## Capabilities

### New Capabilities

- `command-surface`: single-source `CommandCatalog`, `CommandMeta`, `describe`, and `skill` generation.
- `mcp-surface`: transport-agnostic MCP tools, resources, structured errors, and progress notifications derived from `CommandCatalog`.
- `daemon-mcp-transport`: single-daemon `unixd-mcp` socket activation, shared Streamable HTTP routing, and stateless stdio bridge (`mcp-unixd` feature).

### Modified Capabilities

- `usage-spec`: `--usage-spec` reads visibility and metadata from `CommandCatalog` so hidden commands match `describe`, `skill`, and MCP.

## Impact

1. Code: new opt-in modules under `ctl-core/src/` (`catalog`, `describe`, `skill`, `mcp`), keeping `ctl-text`, `ctl-layout`, `ctl-term`, and `ctl-input` untouched.
2. Binary size: `describe`, `skill`, `mcp`, and `mcp-unixd` sit behind opt-in Cargo features so existing `.text` size budgets (`cli`, `help`, `view`, `app`, `usage`, `input*`) stay unchanged when off.
3. Release: additive features on the `0.8.0-rc` series, ready for adoption by `verctl`, `qctl`, `forkctl`, `rawr`, `kiban`, and `pm`.

[input-schema]: ../archive/2026-12-06-input-schema/proposal.md
[ledger]: ../../../tasks.yaml
[unixd-pr94]: https://github.com/victor-software-house/unixd/pull/94
