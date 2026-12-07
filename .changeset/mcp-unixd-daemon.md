---
"ctl-core": "patch"
---

Add the opt-in `mcp-unixd` feature wiring `unixd` (`unixd-mcp` + `unixd-service`) for single-daemon MCP transport over private `0600` Unix domain sockets: `ctl_core::mcp::unixd` (`McpDaemonConfig` with `bon::Builder`, `ServeMode`, `McpTransportError`, `McpServer::serve_unixd` / `serve_daemon` / `serve_daemon_until_signal`, `bridge_stdio`, `bridge_stdio_io`, `install_service`, `uninstall_service`, and platform unit renderers) plus built-in `<cli> mcp` (`--stdio`, `--in-process`, `serve`, `install`, `uninstall`) through `App::run_mcp`.
