# bok-ergonomics Specification

## Purpose

Define workspace-wide `bok` derive adoption across `ctl-core` crates: scoped per-crate features, zero-dep leaf boundaries, secret-safe `const` builders, zero `too_many_arguments` suppressions, `EnumStr` codecs, and strict binary-size budgets.

## Requirements

### Requirement: Workspace pins latest own-crate releases with scoped `bok` features

The workspace manifest SHALL declare `bok` at `0.0.5` or newer with `default-features = false` and `unixd` at `0.1.0-rc.3` or newer.
Each member crate SHALL enable only the `bok` derive features it uses, and zero-dep leaf crates (`ctl-agents`, `ctl-text`, `ctl-macros`) SHALL NOT depend on `bok`.

#### Scenario: Member feature resolution stays minimal

- **WHEN** `ctl-core` is compiled with `--no-default-features --features cli` and `ctl-agents` is compiled standalone
- **THEN** `ctl-agents`, `ctl-text`, and `ctl-macros` have zero `bok` dependency and `cargo deny check` reports zero duplicate crate versions

#### Scenario: Redundant facade dependency entries are absent

- **WHEN** `crates/core/Cargo.toml` features `skill` and `mcp-unixd` are inspected
- **THEN** neither feature lists a redundant `"dep:bok"` entry

### Requirement: Existing `bok` builders adopt 0.0.2 features without exposing secrets

All `bok::Builder` types in `ctl-forge`, `ctl-core`, and `ctl-fixture` SHALL adopt `default_impl`, `const`, `push_into`, `insert_into`, and `on(...)` where applicable and drop redundant `state_mod` attributes.
Builders carrying secret fields such as `TokenResolver` SHALL NOT derive plain `Debug` over field values.

#### Scenario: Const request builder compiles in const context

- **WHEN** `RetryPolicy::builder().max_retries(3).build()` or `CreatePullRequest::builder()` is evaluated in a `const` item
- **THEN** compilation succeeds and matches the runtime value

#### Scenario: Secret token remains redacted in builder Debug output

- **WHEN** `TokenResolver::builder().explicit("ghp_secret_value")` is formatted with `{:?}`
- **THEN** the formatted output does not contain `ghp_secret_value`

### Requirement: Internal multi-argument functions eliminate `too_many_arguments` suppressions

Internal functions with eight or more parameters (`McpServer::new`, `dispatch_parsed_mcp`, `join_on_levels`, and `FrameContext::new`) SHALL use `#[bok::builder]` or a `bok::Builder` struct so no `#[expect(clippy::too_many_arguments)]` suppression remains in workspace crates.

#### Scenario: Clippy runs without argument-count suppressions

- **WHEN** `rg 'too_many_arguments' crates/` is run across the workspace
- **THEN** zero matches are returned and CI `clippy --all-targets` passes

### Requirement: Unit enum string codecs derive `bok::EnumStr`

Unit enums with canonical string forms in `ctl-layout` (`Frame`, `RowSeparation`, `RecordStyle`, `WidthBalance`) and `ctl-core` (`ServiceMechanism`, `TableFit`, `JsonLayout`, `Shell`) SHALL derive `bok::EnumStr` with `copy` and `trim` where whitespace-tolerant parsing applies, exposing `const fn parse_str` and `NAMES`.

#### Scenario: Environment variable parsing trims whitespace and accepts aliases

- **WHEN** `CTL_TABLE_FIT=" shrink "` or `SHELL="pwsh"` is parsed via `TableFit::parse_str` or `Shell::parse_str`
- **THEN** `TableFit::parse_str` returns `Some(TableFit::Shrink)` and `Shell::parse_str` returns `Some(Shell::PowerShell)`

#### Scenario: Unknown enum value lists canonical names

- **WHEN** an invalid value `"wide"` is parsed for `TableFit`
- **THEN** parsing fails and the diagnostic lists values sourced from `TableFit::NAMES`

### Requirement: Binary-size budgets stay green across all feature tiers

Adopting `bok` derives across `ctl-core`, `ctl-layout`, and `ctl-input` SHALL keep every tier in `[workspace.metadata.size.tiers]` within its configured `tolerance-percent = 2` budget.

#### Scenario: Release size check passes on all tiers

- **WHEN** CI runs `mise run check:size` on the release build
- **THEN** every tier in `[workspace.metadata.size.tiers]`, including `cli`, `help`, and `view`, passes within budget
