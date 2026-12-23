# Design: Native progressive skills, agent help, and global similarity suggestions

## Context

Every `*ctl` CLI shares `ctl-core` for parsing, help rendering, `CommandCatalog`, structured errors, and built-in meta verbs (`describe`, `skill`, `man`, `mcp`).
Keeping `clap/suggestions` off avoids pulling `strsim` and Clap's suggestion code into minimal tiers, while leaving users and agents without typo recovery.
Consumer skills also need progressive disclosure so thin committed `SKILL.md` stubs never churn on binary releases, live guides stay within a complexity-proportional token budget, and deep-dive topics load only on demand.

## Decisions

1. **Single API, zero compatibility shims.**
   Delete `SkillProse` and `App::with_skill_prose` cleanly inside `0.9.0-rc.8` rather than keeping parallel v1/v2 APIs.
   Name setters after their setting without a `with_` prefix (`App::skill`, `App::agent_help`, `App::agent_mode`, `SkillDoc::description`, `SkillDoc::budget`).

2. **Type-safe `SkillDoc` enforcing contracts by construction.**
   - `SkillName` validates `agentskills.io` slug rules (1–64 lowercase ASCII `[a-z0-9-]`, no leading/trailing hyphen, no `--`).
   - `SkillDescription` enforces 1–1024 non-empty characters.
   - `SkillFrontmatter` covers all six `agentskills.io` fields (`name`, `description`, `license`, `compatibility` up to 500 chars, string-to-string `metadata`, space-delimited `allowed-tools`).
   - `SkillDoc::builder()` and `SkillTopic::builder()` (`bon` typestate builders) enforce required fields at compile time, and the zero-`syn` error-recovering `ctl-macros` crate (`skill!`, `topic!`, `doc!`, `text!`) provides reading-order authoring with `rust-analyzer` completion probes, `IntoSpans` single-or-collection trait dispatch, hard line breaks (`Role::LineBreak` / `br;`), compile-time auto-dedenting `code_block`, and `const fn` static validation with zero runtime binary overhead.
   - Ordered `SkillPart` / catalog slots let callers compose semantic `Document` trees (via `skill!`/`topic!`/`doc!`/`text!` or builders) alongside live `CommandCatalog` tables (`Commands`, `Examples`, `Environment`, `Errors`, `Topics`).
   - When callers omit explicit catalog slots, `SkillDoc` appends the applicable compact catalog sections in deterministic order.
   - Tier 2 (`<cli> skill`) renders a compact command table plus a pointer to `<cli> describe <command> --json` and `<cli> <command> --help` rather than dumping every flag unconditionally; `--full` provides the expanded escape hatch and `--format pretty|markdown` selects terminal vs GFM Markdown projection.
   - Tier 2 ends with a configurable runtime sentinel (`[<bin>:skill] end of guide v<version>`) and never refuses piped stdout.
   - Tier 1 (`<cli> skill --stub`) emits a ~20-line portable stub configured via `StubConfig` with zero binary version churn, ready to ship inside signed release archives via `packslip`.
   - `SkillBudget` defaults to `SkillBudget::Scaled` (proportional to visible commands, input properties, enum variants, and topics, clamped to a configurable range) and supports fixed caps (`SkillBudget::Fixed`) or disabling (`SkillBudget::Unlimited`).

3. **Dedicated `AgentHelp` footer separate from `Examples`.**
   - `cli/help.rs` renders `AgentHelp` as its own `Section` (default heading `"Agent"`) after `Examples`, never inside `Examples`.
   - Default placement is `AgentHelpPlacement::LongOnly` (`--help` and `help`), keeping `-h` compact; `AgentHelpPlacement::ShortAndLong` opts into `-h` as well.
   - When `feature = "skill"` is enabled and built-in `skill` is active (not disabled and not shadowed by a CLI-declared `skill` subcommand), `App` applies a configurable default `AgentHelp` footer on root `--help`, overridable via `App::agent_help` and disableable via `App::without_agent_help`.

4. **Zero-subprocess agent detection and error recovery.**
   - Zero-dependency `ctl-agents` leaf crate (re-exported as `ctl_core::agent`) inspects audited coding-agent environment signals aligned with `mise-agent-env`, `@vercel/detect-agent`, and `unjs/std-env` with compound editor guards and zero subprocess calls.
   - Opt-out via `CTL_NO_AGENT_MODE`, `<ENV_PREFIX>_NO_AGENT_MODE`, or `App::agent_mode(AgentMode::Never)` / `App::without_agent_mode()`.
   - When active on a non-machine exit-2 parse error, `App::clap_error` appends the targeted command's summary help to stderr.
   - Exit 0 runs and machine formats (`--json`, `tsv`, `csv`, etc.) are never modified.
   - `ctl-fixture::scrub_env` scrubs agent environment variables so consumer integration tests stay deterministic when executed by agents.

5. **Zero-dependency global similarity matching.**
   - One pure matcher in `app/error_body/similarity.rs` ranks candidates by case-insensitive exact match, prefix match, substring match (length >= 3), and Damerau-Levenshtein distance with a tight length-scaled ceiling to avoid false positives.
   - Wired into `App::clap_error` for `InvalidSubcommand` (visible subcommands, visible aliases, and enabled built-in verbs `describe`/`skill`/`man`/`mcp`), `UnknownArgument` (`--long` flags and visible aliases), and `InvalidValue` (visible possible values), working with or without `error-context` and without duplicating tips when a consumer enables `clap/suggestions`.
   - Wired into built-in `describe`, `man`, and `skill <topic>` unknown-target errors.
   - Disableable via `App::without_suggestions()`.
