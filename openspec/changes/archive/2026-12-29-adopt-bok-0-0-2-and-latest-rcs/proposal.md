# Proposal: Adopt `bok` 0.0.2 and `unixd` 0.1.0-rc.2 across `ctl-core`

Queue row: [CTC-098][tasks].

## Motivation

`ctl-core` currently pins `bok` `0.0.1` and `unixd` `0.1.0-rc.1` in [Cargo.toml][cargo-toml].
Both crates have newer releases on crates.io: [`bok` 0.0.2][bok-pr-30] adds `#[bok(const)]`, `#[bok(default_impl)]`, `#[bok(push)]` and `#[bok(push_into)]`, `#[bok(insert_into)]`, `#[bok(on(TypePattern, ...))]`, `#[bok(const_fn)]` on `With`, `#[bok(trim)]` and `const fn parse_str` on `EnumStr`, and `#[bok(inline)]` on `Defaults`; `unixd` `0.1.0-rc.2` is an additive release.

A workspace audit found widespread hand-written builder, setter, getter, and string-enum boilerplate across `ctl-core`, `ctl-forge`, `ctl-fixture`, `ctl-layout`, and `ctl-input`:

1. 11 existing `bok` structs still carry manual `Default` impls, redundant `state_mod` attributes, manual `push`/`insert` helper methods, or non-`const` builders.
2. 4 internal functions carry `#[expect(clippy::too_many_arguments)]` suppressions (`McpServer::new`, `dispatch_parsed_mcp`, `join_on_levels`, and `FrameContext::new`).
3. 14+ option and config structs hand-roll `with_*` setters and getters (including 21 `Option` setters on `ctl_input::Limits` and `PromptGlyphs` presets).
4. 9 unit enums (`ServiceMechanism`, `Frame`, `RowSeparation`, `RecordStyle`, `WidthBalance`, `TableFit`, `JsonLayout`, `Shell`, `ColorMode`) hand-roll `as_str`, `FromStr`, and `Display` codecs, duplicating static variant tables in `table_options.rs`, `choice.rs`, and `completion/detect.rs`.
5. `ctl-core`'s [crate manifest][core-cargo] declares redundant `"dep:bok"` entries under `skill` and `mcp-unixd`, and [Cargo.toml][cargo-toml] enables default `bok` features at workspace level instead of per-crate feature selection.

## Changes

1. Bump workspace `bok` to `0.0.2` (with `default-features = false` in [Cargo.toml][cargo-toml] and explicit per-crate features) and `unixd` to `0.1.0-rc.2`, and drop redundant `"dep:bok"` entries in [`crates/core/Cargo.toml`][core-cargo].
2. Upgrade all existing `bok` structs across `ctl-forge`, `ctl-core`, and `ctl-fixture` to `0.0.2` features (`const`, `default_impl`, `push_into`, `insert_into`, `iter_into`, `on(...)`, `Getters`) without breaking public APIs or redaction of secret fields.
3. Replace all 4 `#[expect(clippy::too_many_arguments)]` functions with `#[bok::builder]` or `const` `Builder` structs.
4. Derive `bok::With`, `bok::Getters`, `bok::Defaults`, and `bok::EnumStr` (`copy`, `trim`) across `ctl-core`, `ctl-layout`, and `ctl-input`, collapsing duplicated enum tables and TOML-backed `PromptGlyphs` presets while keeping `ctl-agents`, `ctl-text`, and `ctl-macros` zero-dep and all 16 binary-size budgets green.

## Capabilities

### New Capabilities

- [`bok-ergonomics`][spec-bok]: Workspace-wide `bok` 0.0.2 adoption, compile-time `EnumStr` codecs, `const` builders and setters, and zero `too_many_arguments` suppressions under strict binary-size and zero-dependency leaf guardrails.

### Modified Capabilities

None. Public method signatures, wire formats, and error messages stay compatible.

## Impact

- Workspace [Cargo.toml][cargo-toml], `Cargo.lock`, [`crates/core/Cargo.toml`][core-cargo], [`crates/forge/Cargo.toml`][forge-cargo], [`crates/fixture/Cargo.toml`][fixture-cargo], [`crates/layout/Cargo.toml`][layout-cargo], [`crates/input/Cargo.toml`][input-cargo].
- Source modules across `ctl-forge`, `ctl-core`, `ctl-fixture`, `ctl-layout`, and `ctl-input`.
- Releases as `ctl-core` `0.9.0-rc.17`, unblocking downstream `verctl` (`VER-203`) to adopt `bok` `0.0.2` with zero duplicate crate versions.

[tasks]: ../../../../tasks.yaml
[cargo-toml]: ../../../../Cargo.toml
[core-cargo]: ../../../../crates/core/Cargo.toml
[forge-cargo]: ../../../../crates/forge/Cargo.toml
[fixture-cargo]: ../../../../crates/fixture/Cargo.toml
[layout-cargo]: ../../../../crates/layout/Cargo.toml
[input-cargo]: ../../../../crates/input/Cargo.toml
[spec-bok]: specs/bok-ergonomics/spec.md
[bok-pr-30]: https://github.com/victor-software-house/bok/pull/30
