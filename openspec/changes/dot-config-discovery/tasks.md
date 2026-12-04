# Tasks: `.config/` configuration discovery and `.config/input.toml` repository limits

Tracked as [CTC-077][ledger].
Compile, format, lint, size-budget, and test tasks run on PR CI or the build host.

## 1. Configuration discovery and `.config/input.toml` limits

- [x] 1.1 Add `CONFIG_DIR` and `ConfigLocator` in [`ctl-input/src/config.rs`][config-rs] with `.config/<name>.<ext>` lookup, optional `allow_root(true)`, explicit override bypass, custom `dir`/`formats`, and strict ambiguity errors.
  Verify: integration tests in [`ctl-input/tests/it/config.rs`][config-test] cover single match, missing file, root fallback, cross-location and cross-format ambiguity, broken symlinks, and explicit override.
- [x] 1.2 Move `REPO_FILE` from `.ctl/input.yaml` to `.config/input.toml` (with format-appropriate constant when `toml` is disabled), ungate `use_repo_limits`, `Loosened`, and `Raise::InRepository`/`Raise::InProcess` across every format feature, remove `Raise::InTool`, and route `use_repo_limits` through `ConfigLocator::new("input")`.
  Verify: `ctl-input` tests, `ctl-core/tests/input_limits.rs`, `ctl-core/tests/input_toml.rs`, `ctl-core/tests/input_toml_alone.rs`, and `mise run check:features` pass in CI.
- [x] 1.3 Update crate documentation, `ctl-core/AGENTS.md`, `.text` size budgets if changed, and add a `.changeset/` fragment.
  Verify: `mise run verify`, `mise run specs`, `mise run specs:budget`, and `mise run check:size` pass in CI.

[ledger]: ../../../tasks.yaml
[config-rs]: ../../../ctl-input/src/config.rs
[config-test]: ../../../ctl-input/tests/it/config.rs
