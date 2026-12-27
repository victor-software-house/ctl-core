# Tasks: Adopt `bok` 0.0.2 and `unixd` 0.1.0-rc.2 across `ctl-core`

Queue row: [CTC-098][tasks].
Design: [design.md][design].

## 1. Wave 1: Dependency bump and existing `bok` upgrades

- [ ] 1.1 Bump workspace `bok` to `0.0.2` (`default-features = false`) and `unixd` to `0.1.0-rc.2` in [Cargo.toml][cargo-toml], update `Cargo.lock`, enable scoped `bok` features per crate, and remove redundant `"dep:bok"` entries in [`crates/core/Cargo.toml`][core-cargo].
  Verify: `mise run deps` locally and CI `cargo deny check` plus `check:features` pass with zero duplicate crate versions.
- [ ] 1.2 Upgrade `ctl-forge` `bok` structs (`RetryPolicy`, `GitHubConfig`, PR/commit request structs, `TokenResolver`) to `const`, `default_impl`, `iter_into`, and `push_into`, keeping `TokenResolver` secret redaction intact, and derive `Getters` on `GitHubClient`.
  Verify: CI `Verify` passes all `ctl-forge` unit, redaction, and doc tests.
- [ ] 1.3 Upgrade `ctl-core` (`SkillTopic`, `SkillDoc`, `SurfaceCrawl`, `McpDaemonConfig`) and `ctl-fixture` (`SurfaceRunner`) to `0.0.2` attributes, derive `With` (`no_prefix, const_fn`) on `CommandHints` and `BudgetFormula`, derive `EnumStr` (`copy`) on `ServiceMechanism`, and replace `McpServer::new`, `dispatch_parsed_mcp`, and `join_on_levels` with `#[bok::builder]`.
  Verify: CI `Verify` and `check:features` pass with zero public API regressions.

## 2. Wave 2: Boilerplate deletion across `ctl-core`, `ctl-layout`, and `ctl-input`

- [ ] 2.1 Derive `bok::With` and `bok::Getters` on `ctl-core` option/error/prompt structs (`PromptGlyphs` with TOML-backed `bok::Defaults`, `PromptTheme`, `RenderOptions`, `ParseFailure`, `ErrorBody`, `InputProblem`, `SchemaSpec`, `CachePolicy`, `AgentHelp`) and convert `FrameContext` to a `const` `Builder` + `Getters`, removing the last `too_many_arguments` suppression.
  Verify: `rg 'too_many_arguments' crates/` returns zero matches and CI `Verify` passes.
- [ ] 2.2 Derive `bok::EnumStr` (`copy`, `trim`) on `ctl-layout` (`Frame`, `RowSeparation`, `RecordStyle`, `WidthBalance`) and `ctl-core` (`TableFit`, `JsonLayout`, `Shell`, and `ColorMode` if size budget permits), collapsing duplicated tables in `table_options.rs`, `choice.rs`, and `completion/detect.rs`.
  Verify: CI `Verify` passes all CLI, env-flag, completion, and snapshot tests.
- [ ] 2.3 Add scoped `bok` (`with`, `getters`) to `ctl-input` and derive `With` (`const_fn`) on `Limits`, `With` (`const_fn`) + `Getters` on `ConfigSearch`, and `Getters` on `LocatedConfig`.
  Verify: CI `Verify` passes all `ctl-input` tests across default and `--all-features`.
- [ ] 2.4 Add a `.changeset/` patch fragment for `ctl-core` `0.9.0-rc.17`, verify all 16 binary-size budgets and full CI gates pass, land the stack, and publish `ctl-core` `0.9.0-rc.17`.
  Verify: CI `check:size`, `Verify`, and release publish workflow succeed and `ctl-core` `0.9.0-rc.17` appears in crates.io sparse index.

[tasks]: ../../../tasks.yaml
[design]: design.md
[cargo-toml]: ../../../Cargo.toml
[core-cargo]: ../../../crates/core/Cargo.toml
