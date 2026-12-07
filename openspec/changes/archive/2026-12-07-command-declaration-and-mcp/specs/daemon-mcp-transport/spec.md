# Single-daemon MCP transport over unixd

## Purpose

Define the opt-in `mcp-unixd` feature connecting `ctl-core` CLIs to the single-daemon `unixd-mcp` socket topology so concurrent agent sessions never duplicate tool daemons.

## ADDED Requirements

### Requirement: Stateless stdio bridge by default

When feature `mcp-unixd` is enabled, `<cli> mcp` (and `<cli> mcp --stdio`) SHALL run `unixd_mcp::stdio_bridge` against `<runtime-dir>/<tool>/<tool>-mcp.sock`, waking the single shared tool daemon on demand and exiting `0` when `stdin` closes.

#### Scenario: Concurrent stdio clients share one daemon process

- **WHEN** two agents launch `<cli> mcp` concurrently
- **THEN** both connect to the single `<cli> mcp serve` daemon PID via the `0600` Unix socket, and closing one agent's `stdin` exits only that bridge

### Requirement: Named socket-activated daemon verb

`<cli> mcp serve` SHALL adopt the `mcp` socket via `unixd` named socket activation (`launch_activate_socket` on macOS, `LISTEN_FDNAMES` on Linux) or managed mode, enforce `PeerPolicy`, and serve Streamable HTTP MCP over the Unix socket for both `stdio_bridge` and the shared local `unixd-mcp` loopback router.

#### Scenario: Daemon listens only on its private Unix socket

- **WHEN** `<cli> mcp serve` starts under `launchd` or `systemd --user`
- **THEN** it binds zero TCP ports and accepts peer-verified connections on `<runtime-dir>/<tool>/<tool>-mcp.sock`

### Requirement: Explicit in-process disable path

`<cli> mcp --in-process` SHALL bypass `unixd` and serve `McpServer` directly on `stdin` and `stdout` without creating or connecting to any socket.

#### Scenario: Isolated test runs in-process MCP without a daemon

- **WHEN** a test invokes `<cli> mcp --in-process`
- **THEN** `initialize` and `tools/call` succeed over pipes with no runtime socket directory required
