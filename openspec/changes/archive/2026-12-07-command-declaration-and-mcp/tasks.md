# Tasks: single-source command catalog and single-daemon MCP surface

Tracked as [CTC-076][ledger].
Compile, format, lint, size-budget, and test tasks run on the build host or PR CI.

## 1. Single-source `CommandCatalog` and `CommandMeta`

- [x] 1.1 Add `CommandCatalog`, `CommandMeta`, `CommandHints`, `Exposure`, and `App::catalog` in `ctl-core`, reusing [`App::input_schema`][input-schema] ([CTC-070][ledger]) and aligning `--usage-spec` hidden-command visibility.
  Verify: unit and snapshot tests confirm `CommandCatalog` matches Clap flags, defaults, choices, required keys, and hidden commands with zero drift.
- [x] 1.2 Add opt-in `describe` feature (`<cli> describe [path...]`) and `skill` feature (`<cli> skill`) rendering deterministic JSON, pretty, and `SKILL.md` output from `CommandCatalog`.
  Verify: snapshot tests cover `describe --format json`, `describe <subcommand>`, and `skill` output; `check:size` confirms existing tiers are unchanged when features are off.

## 2. Transport-agnostic MCP surface (`feature = "mcp"`)

- [x] 2.1 Add `ctl-core/src/mcp/` generating MCP `tools/list`, `resources/list`, `resources/read`, and in-process `tools/call` dispatch over [CTC-043][ledger] (`input-document`), [CTC-067][ledger] (`structured-errors`), and [CTC-063][ledger] (`stream-records`).
  Verify: integration tests run `initialize`, `tools/list`, `tools/call` (success, validation error, handler `CommandError`, and streaming progress), and `resources/read` with zero subprocesses.

## 3. Single-daemon `unixd-mcp` integration (`feature = "mcp-unixd"`)

- [x] 3.1 Wire `<cli> mcp` (default stateless `unixd_mcp::stdio_bridge`), `<cli> mcp serve` (named socket activation + idle exit), `<cli> mcp --in-process`, and `<cli> mcp install` / `uninstall` once [`unixd` UXD-012][unixd-pr94] lands.
  Verify: integration test runs three concurrent `<cli> mcp` stdio clients against one `<cli> mcp serve` daemon PID and verifies clean exit on stdin EOF.
- [x] 3.2 Record new `.text` tier measurements for `describe`, `skill`, `mcp`, and `mcp-unixd` in [`Cargo.toml`][cargo-toml] and update [`docs/presentation.md`][presentation].
  Verify: `mise run check:size`, `mise run specs`, `mise run specs:budget`, and CI verify pass.

[ledger]: ../../../../tasks.yaml
[input-schema]: ../2026-12-06-input-schema/proposal.md
[unixd-pr94]: https://github.com/victor-software-house/unixd/pull/94
[cargo-toml]: ../../../../Cargo.toml
[presentation]: ../../../../docs/presentation.md
