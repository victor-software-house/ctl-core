# Tasks: Adopt `bok` 0.0.2 and `unixd` 0.1.0-rc.2 across `ctl-core`

Queue row: [CTC-098][tasks].
Design: [design.md][design].

## 1. Wave 1: Dependency bump and existing `bok` upgrades

- [x] 1.1 Bump workspace `bok` to `0.0.2` (`default-features = false`) and `unixd` to `0.1.0-rc.2` in [Cargo.toml][cargo-toml], update `Cargo.lock`, enable scoped `bok` features per crate, and remove redundant `"dep:bok"` entries in [`crates/core/Cargo.toml`][core-cargo].
  Verify: `mise run deps` locally and CI `cargo deny check` plus `check:features` pass with zero duplicate crate versions.
  Note (2026-12-27T08:13Z): Landed in [PR 481][pr-481] and finalized in [PR 483][pr-483]; pinned `bok` `0.0.2` (`default-features = false`) and `unixd` `0.1.0-rc.2` with scoped per-crate features and passed CI `Verify` ([run 52074437906][run-483]) with zero duplicate crate versions.
- [x] 1.2 Upgrade `ctl-forge` `bok` structs (`RetryPolicy`, `GitHubConfig`, PR/commit request structs, `TokenResolver`) to `const`, `default_impl`, `iter_into`, and `push_into`, keeping `TokenResolver` secret redaction intact, and derive `Getters` on `GitHubClient`.
  Verify: CI `Verify` passes all `ctl-forge` unit, redaction, and doc tests.
  Note (2026-12-27T08:13Z): Landed in [PR 481][pr-481] and [PR 483][pr-483] across [http.rs][forge-http], [github.rs][forge-github], [rest.rs][forge-rest], [graphql.rs][forge-graphql], and [auth.rs][forge-auth]; secret redaction kept intact and CI `Verify` ([run 52074437906][run-483]) passed all unit, redaction, and doc tests.
- [x] 1.3 Upgrade `ctl-core` (`SkillTopic`, `SkillDoc`, `SurfaceCrawl`, `McpDaemonConfig`) and `ctl-fixture` (`SurfaceRunner`) to `0.0.2` attributes, derive `With` (`no_prefix, const_fn`) on `CommandHints` and `BudgetFormula`, derive `EnumStr` (`copy`) on `ServiceMechanism`, and replace `McpServer::new`, `dispatch_parsed_mcp`, and `join_on_levels` with `#[bok::builder]`.
  Verify: CI `Verify` and `check:features` pass with zero public API regressions.
  Note (2026-12-27T08:13Z): Landed in [PR 481][pr-481] and [PR 483][pr-483]; upgraded `ctl-core` and `ctl-fixture` builders, derived `With` and `EnumStr`, and replaced all three internal functions with `#[bok::builder]`; CI `Verify` ([run 52074437906][run-483]) and `Semver check` passed.

## 2. Wave 2: Boilerplate deletion across `ctl-core`, `ctl-layout`, and `ctl-input`

- [x] 2.1 Derive `bok::With` and `bok::Getters` on `ctl-core` option/error/prompt structs (`PromptGlyphs` with TOML-backed `bok::Defaults`, `PromptTheme`, `RenderOptions`, `ParseFailure`, `ErrorBody`, `InputProblem`, `SchemaSpec`, `CachePolicy`, `AgentHelp`) and convert `FrameContext` to a `const` `Builder` + `Getters`, removing the last `too_many_arguments` suppression.
  Verify: `rg 'too_many_arguments' crates/` returns zero matches and CI `Verify` passes.
  Note (2026-12-27T08:13Z): Landed in [PR 483][pr-483]; derived `With`, `Getters`, TOML-backed `Defaults` ([prompt_glyphs.toml][prompt-glyphs-toml]), and `const` `Builder` on `FrameContext`; `rg 'too_many_arguments' crates/` returns zero matches and CI `Verify` ([run 52074437906][run-483]) passed.
- [x] 2.2 Derive `bok::EnumStr` (`copy`, `trim`) on `ctl-layout` (`Frame`, `RowSeparation`, `RecordStyle`, `WidthBalance`) and `ctl-core` (`TableFit`, `JsonLayout`, `Shell`, and `ColorMode` if size budget permits), collapsing duplicated tables in `table_options.rs`, `choice.rs`, and `completion/detect.rs`.
  Verify: CI `Verify` passes all CLI, env-flag, completion, and snapshot tests.
  Note (2026-12-27T08:13Z): Landed in [PR 483][pr-483] for all seven enums (`ColorMode` later adopted `EnumStr` in [PR 505][pr-505]), collapsing duplicated tables; CI `Verify` ([run 52074437906][run-483]) passed all CLI, env-flag, completion, and snapshot tests.
- [x] 2.3 Add scoped `bok` (`with`, `getters`) to `ctl-input` and derive `With` (`const_fn`) on `Limits`, `With` (`const_fn`) + `Getters` on `ConfigSearch`, and `Getters` on `LocatedConfig`.
  Verify: CI `Verify` passes all `ctl-input` tests across default and `--all-features`.
  Note (2026-12-27T08:13Z): Landed in [PR 483][pr-483]; gated optional `bok` in [`crates/input/Cargo.toml`][input-cargo] and derived `With` and `Getters` in [limits.rs][input-limits] and [discover.rs][input-discover]; CI `Verify` ([run 52074437906][run-483]) passed across default and `--all-features`.
- [x] 2.4 Add a `.changeset/` patch fragment for `ctl-core` `0.9.0-rc.17`, verify all 16 binary-size budgets and full CI gates pass, land the stack, and publish `ctl-core` `0.9.0-rc.17`.
  Verify: CI `check:size`, `Verify`, and release publish workflow succeed and `ctl-core` `0.9.0-rc.17` appears in crates.io sparse index.
  Note (2026-12-27T08:24Z): Changeset landed in [PR 483][pr-483] with all 16 size tiers and CI `Verify` ([run 52074437906][run-483]) passing; [PR 484][pr-484] and release [run 52080763891][run-484] published `ctl-core` `0.9.0-rc.17` to crates.io (`pubtime 2026-12-27T08:24:11Z`).

[tasks]: ../../../../tasks.yaml
[design]: design.md
[cargo-toml]: ../../../../Cargo.toml
[core-cargo]: ../../../../crates/core/Cargo.toml
[forge-http]: ../../../../crates/forge/src/http.rs
[forge-github]: ../../../../crates/forge/src/github.rs
[forge-rest]: ../../../../crates/forge/src/github/rest.rs
[forge-graphql]: ../../../../crates/forge/src/github/graphql.rs
[forge-auth]: ../../../../crates/forge/src/auth.rs
[prompt-glyphs-toml]: ../../../../crates/core/src/assets/prompt_glyphs.toml
[input-cargo]: ../../../../crates/input/Cargo.toml
[input-limits]: ../../../../crates/input/src/limits.rs
[input-discover]: ../../../../crates/input/src/discover.rs
[pr-481]: https://github.com/victor-software-house/ctl-core/pull/481
[pr-483]: https://github.com/victor-software-house/ctl-core/pull/483
[run-483]: https://github.com/victor-software-house/ctl-core/actions/runs/52074437906
[pr-484]: https://github.com/victor-software-house/ctl-core/pull/484
[run-484]: https://github.com/victor-software-house/ctl-core/actions/runs/52080763891
[pr-505]: https://github.com/victor-software-house/ctl-core/pull/505
