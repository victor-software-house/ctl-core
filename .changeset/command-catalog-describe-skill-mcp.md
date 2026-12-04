---
ctl-core: patch
---

Add single-source `CommandCatalog`, opt-in `describe` and `skill` verbs, and transport-agnostic `mcp` server.

- Add `catalog::CommandCatalog`, `CommandMeta`, `CommandHints`, `Exposure`, `ErrorKindDoc`, `CommandExample`, `CatalogReport`, and `App::catalog` reusing `App::input_schema` and aligning `--usage-spec` visibility.
- Add opt-in `describe` (`<cli> describe [path...]`) and `skill` (`<cli> skill`) features with `App::without_describe`, `App::without_skill`, and `App::with_skill_prose`.
- Add opt-in `mcp` feature with `mcp::McpServer`, `McpPolicy`, `App::mcp_policy`, and `App::mcp_server` dispatching `tools/list`, `tools/call`, `resources/list`, and `resources/read` in-process with zero subprocesses.
