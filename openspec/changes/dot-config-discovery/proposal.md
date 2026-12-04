# Proposal: `.config/` configuration discovery and `.config/input.toml` repository limits

Tracked as [CTC-077][ledger].

## Motivation

Every `ctl` CLI currently hardcodes `.ctl/<tool>.yaml` paths on its own and `ctl-input` hardcodes `.ctl/input.yaml` behind `#[cfg(feature = "yaml")]` in [`ctl-input/src/limits.rs`][limits-rs].
TOML-only builds (`input-toml` without `input-yaml`) cannot read repository limits at all and fall back to `"the tool sets this limit"`.
Standardizing configuration under `.config/` with TOML as the default format and optional single-file root configs removes the ad-hoc `.ctl/` directory across tools and eliminates duplicated path-resolution logic (operator, 2026-12-04).

## Changes

1. Add `ctl_input::CONFIG_DIR` (`".config"`) and `ctl_input::ConfigLocator` in `ctl-input/src/config.rs` to discover `<root>/.config/<name>.<ext>` and optionally `<root>/<name>.<ext>` across registered formats, rejecting ambiguous matches with an `InputError` naming every conflicting file.
2. Move `REPO_FILE` from `.ctl/input.yaml` to `.config/input.toml` when `toml` is enabled (`.config/input.yaml` when only `yaml` is enabled, `.config/input.json` when only `json` is enabled), and remove the `yaml` feature gate from `REPO_FILE`, `use_repo_limits`, `Loosened`, `Raise::InRepository`, and `Raise::InProcess`.
3. Remove `Raise::InTool`, route `use_repo_limits` through `ConfigLocator::new("input")`, and update limit messages, docs, and integration tests across `ctl-input` and `ctl-core`.

## Capabilities

### Modified Capabilities

- `declared-input`: add repository configuration discovery via `ConfigLocator` under `.config/` with optional root fallback and ambiguity rejection; enable `.config/input.toml` repository limits across every input format feature.

## Impact

- Breaking change during the `0.8.0-rc` series: `REPO_FILE` moves from `.ctl/input.yaml` to `.config/input.toml` with no legacy alias, and `Raise::InTool` is removed.
- Existing `input-toml` and `input-json` `.text` size tiers grow slightly from adding `ConfigLocator` and `use_repo_limits`; budgets in [`Cargo.toml`][cargo-toml] are updated from measured CI numbers.
- No new third-party dependencies are added.

[ledger]: ../../../tasks.yaml
[limits-rs]: ../../../ctl-input/src/limits.rs
[cargo-toml]: ../../../Cargo.toml
