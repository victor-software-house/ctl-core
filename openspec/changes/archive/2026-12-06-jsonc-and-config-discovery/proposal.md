# Proposal

## Motivation

Every ctl CLI (`verctl`, `qctl`, `forkctl`, `hakkiri`) reads repository configuration from a shared directory.
The family is moving from `.ctl/<tool>.yaml` to `.config/<tool>.toml` as the default, while letting any repository write TOML, YAML, JSONC, or JSON uniformly (operator, 2026-12-03 and 2026-12-04).

Today `ctl-input` lacks JSONC support, orders YAML first in `Formats::builtin()`, only turns on YAML under `ctl-core`'s aggregate `input` feature, and hardcodes `.ctl/input.yaml` behind `feature = "yaml"` for `use_repo_limits`.
Each CLI would otherwise duplicate `.config/<stem>.<ext>` probing, conflict detection, and default-extension error wording.

This change belongs to [CTC-077][ledger].

## Changes

1. Add a zero-dependency `jsonc` feature to `ctl-input` (`JSONC` / `Jsonc`, extension `jsonc`) extending the built-in JSON scanner with line comments (`//`), block comments (`/* ... */`), and trailing commas in arrays and objects.
2. Add `input-jsonc` to `ctl-core` and update the aggregate `input` feature to enable `input-toml`, `input-yaml`, `input-jsonc`, `input-json`, and `validate`.
   Each individual format feature stays opt-in with zero cross-parser dependencies.
3. Reorder `Formats::builtin()` to `toml`, `yaml`, `jsonc`, `json` so TOML is the default first format and JSONC precedes strict JSON.
4. Add `CONFIG_DIR = ".config"`, `Formats::discover`, `Formats::open_config`, `Input::discover_config`, and `Input::open_config`.
   Discovery accepts any registered extension and refuses multiple files for one stem.
   It surfaces missing-feature errors for disabled built-ins, and returns `ErrorKind::NotFound` naming `.config/<stem>.toml` when absent.
5. Move `REPO_FILE` from `.ctl/input.yaml` to `.config/input.toml`, generalize `use_repo_limits` and `Loosened` across all enabled formats (adding `Loosened::file`), and remove `Raise::InTool`.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `declared-input`: adds JSONC, makes TOML first in `Formats::builtin()`, adds `.config/<stem>.<ext>` discovery, and moves repository limits to `.config/input.<ext>` across all enabled formats.

## Impact

1. Code: updates `ctl-input` (`json/scan.rs`, `json.rs`, `json_format.rs`, `format.rs`, `formats.rs`, `limits.rs`, `messages.rs`, `input_error.rs`, `lib.rs`) and `ctl-core` (`Cargo.toml`, `lib.rs`, `app.rs`, `app/error_body.rs`, `examples/size.rs`).
2. API: breaking on `ctl-core` `0.8.0-rc.x` train (`Loosened` gains `file`, `Raise::InTool` removed, `REPO_FILE` moved, `Formats::builtin()` order changed); marked `patch!` in the changeset per release-candidate rules.
3. Size: adds an `input-jsonc` tier to `check:size`; `input` and `input-document` budgets adjust to cover all four formats.
4. Tests and checks: adds JSONC and `.config/` discovery suites and updates `check:features`, `check:tree`, `test:input-json-off`, and `@input_document` snapshots.

[ledger]: ../../../../tasks.yaml
