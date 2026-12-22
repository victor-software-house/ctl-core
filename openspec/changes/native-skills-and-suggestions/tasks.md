# Tasks

- [x] Queue task (`CTC-094`) and follow-up BM25 search row (`CTC-095`) in `tasks.yaml` and validate `openspec/changes/native-skills-and-suggestions/`.
- [x] Implement zero-dependency similarity matcher (`crates/core/src/app/error_body/similarity.rs`) and wire it into `App::clap_error` (commands, built-ins, flags, values) and `describe` / `man` / `skill <topic>` errors, plus `App::without_suggestions`.
- [x] Implement zero-subprocess agent environment detection (`crates/core/src/app/agent.rs`), `AgentMode`, exit-2 targeted help emission in `App::clap_error`, and agent env scrubbing in `crates/fixture/src/command.rs`.
- [x] Implement dedicated `AgentHelp` footer (`crates/core/src/cli/help/agent.rs`) separate from `Examples` with `AgentHelpPlacement`, `App::agent_help`, `App::without_agent_help`, and configurable default when built-in `skill` is active.
- [x] Remove `SkillProse` and `App::with_skill_prose`; implement type-safe progressive `SkillDoc`, `SkillFrontmatter`, `SkillName`, `SkillDescription`, `SkillTopic`, `SkillBudget`, `--stub` / `--frontmatter` / `--full` / `--topics` / `<topic>` built-in skill CLI, MCP skill/topic resources, and `check` / `check_stub` drift verification.
- [x] Add unit, snapshot, and integration tests covering similarity suggestions (with and without `error-context`), agent detection and error help, `AgentHelp` footer rendering, three-tier skill rendering, budget scaling, frontmatter validation, and stub drift checks.
- [x] Update docs (`crates/core/AGENTS.md`, `crates/core/README.md`, `crates/core/src/lib.rs`, `crates/core/Cargo.toml`), add a `patch!` changeset fragment, measure and update Linux x86-64 `.text` size budgets, and verify all CI gates (`verify`, `check:features`, `check:tree`, `check:size`, `verify:coverage`).
