# Proposal: Native progressive skills, agent help, and global similarity suggestions

## Why

`ctl-core` currently exposes a minimal `SkillProse` struct and a flat `render_skill` function that dumps every command's input properties unconditionally into one document.
Consumer CLIs either fall back to external template engines (`askama` or `minijinja`) or ship flat skill output that lacks progressive disclosure, independent stub versioning, complexity-scaled size budgets, and topic drill-down.
At the same time, `ctl-core` keeps `clap/suggestions` disabled for binary size, leaving unknown subcommands, built-in verbs (`describe`, `skill`, `man`, `mcp`), flags, and enum values without "did you mean" recovery hints, and `help.rs` has no dedicated agent footer or agent-mode error recovery.

## What Changes

- Remove `SkillProse`, `App::with_skill_prose`, and the flat `render_skill` signature outright with no backward-compatibility shim (shipping inside the `0.9.0-rc` train as a breaking `patch!`).
- Add a type-safe, zero-template-engine native skill authoring API (`SkillDoc`, `SkillFrontmatter`, `SkillName`, `SkillDescription`, `SkillTopic`, `StubConfig`, `SkillBudget`, `BudgetFormula`, `SkillCheckError`, `bon` typestate builders) backed strictly by semantic `Document` trees (`List`, `CodeBlock::dedent`, typed `Table`/`Column`, `IntoSpans`, `Role::LineBreak`, opt-in `nishiki` highlighting) and the zero-`syn` error-recovering `ctl-macros` proc-macro crate (`skill!`, `topic!`, `doc!`, `text!`), enforcing the `agentskills.io` 6-field frontmatter contract, three-tier progressive disclosure (`--stub`, live guide, `<topic>`), configurable complexity-scaled line budgets, configurable end-of-guide sentinels, and drift/contract verification helpers (`SkillDoc::check`, `SkillDoc::check_stub`, `App::verify_skill`, `App::verify_skill_stub`).
- Extend built-in `<cli> skill` with `<TOPIC>`, `--stub`, `--frontmatter`, `--full`, and `--topics` flags, and expose topic resources alongside `ctl://<bin>/skill` in `McpServer`.
- Add a dedicated, configurable `AgentHelp` footer rendered as its own `Agent` section on `--help` (separate from `Examples`, keeping `-h` brief by default), automatically enabled as a configurable default when built-in `skill` is active and overridable or disableable via `App::agent_help` / `App::without_agent_help`.
- Add zero-subprocess agent environment detection in a dedicated `ctl-agents` leaf crate (re-exported as `ctl_core::agent`, `AgentMode`) that appends targeted command help to stderr on non-JSON exit-2 usage errors when an agent is detected (never on exit 0 or machine formats), overridable via `CTL_NO_AGENT_MODE`, `<ENV_PREFIX>_NO_AGENT_MODE`, and `App::agent_mode` / `App::without_agent_mode`, and shared directly with `ctl-fixture` scrubbing.
- Add a zero-dependency similarity matcher (exact, prefix, substring, and Damerau-Levenshtein distance) wired globally into `App` parse errors (`InvalidSubcommand` including built-in verbs, `UnknownArgument`, `InvalidValue`) in both pretty stderr and `ParseFailure` JSON, as well as built-in `describe`, `man`, and `skill <topic>` lookups, disableable via `App::without_suggestions`.

## Impact

- Breaking change inside `ctl-core 0.9.0-rc` (removes `SkillProse`, `App::with_skill_prose`, and old `render_skill`); documented via a `patch!` changeset fragment.
- Zero new crate dependencies; `clap/suggestions` stays off in `check:tree`.
- Updates `ctl-core` (`app`, `catalog/skill`, `cli/help`, `app/agent`, `app/error_body`, `mcp`) and `ctl-fixture` (`SCRUBBED_ENV_VARS` / `scrub_env`).
- Affected specs: `command-surface`, `entry`, `presentation`.
