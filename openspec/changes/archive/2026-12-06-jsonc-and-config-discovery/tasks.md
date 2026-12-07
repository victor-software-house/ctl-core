# Tasks

## 1. JSONC reader and format (`ctl-input`)

- [x] 1.1 Extend `ctl-input/src/json/scan.rs` and `ctl-input/src/json.rs` with a private `Dialect { Json, Jsonc }` supporting `//` comments, `/* ... */` comments, and trailing commas.
  Verify: `ctl-input/tests/it/jsonc.rs` passes in CI under `--all-features`, and `check:features` compiles `json`, `jsonc`, and `json,jsonc` warning-free.
- [x] 1.2 Add `JSONC` / `Jsonc` in `ctl-input/src/json_format.rs`, wire `jsonc` feature in `ctl-input/Cargo.toml` and `input-jsonc` plus all-four `input` in `ctl-core/Cargo.toml`.
  Verify: `mise-tasks/check/tree.sh` confirms `input-jsonc` links no `toml`, `yamled`, or `serde-saphyr` in CI.

## 2. Uniform `.config/` discovery and TOML default

- [x] 2.1 Reorder `Formats::builtin()` to `toml`, `yaml`, `jsonc`, `json`, export `CONFIG_DIR = ".config"`, and add `Formats::discover`, `Formats::open_config`, `Input::discover_config`, and `Input::open_config`.
  Verify: `ctl-core/tests/input_config.rs` and `ctl-input/tests/it/registry.rs` pass in CI.
- [x] 2.2 Move `REPO_FILE` to `.config/input.toml`, generalize `use_repo_limits` and `Loosened` (`file: String`) across all enabled format features, and remove `Raise::InTool`.
  Verify: `ctl-core/tests/input_limits.rs`, `ctl-core/tests/input_toml_alone.rs`, and `ctl-input/tests/it/messages.rs` pass in CI.

## 3. Feature gates, snapshots, size checks, and docs

- [x] 3.1 Update `ctl-core` feature gates (`lib.rs`, `app.rs`, `app/error_body.rs`, `examples/size.rs`), `mise-tasks/check/{features,tree}.sh`, `mise-tasks/test/input-json-off.sh`, `@input_document` snapshots, and `[workspace.metadata.size.tiers]`.
  Verify: full PR CI (`verify:lint`, `verify:test`, `verify:doc`, `verify:features`, `check:tree`, `check:size`, `semver`) passes on the pushed commit.
- [x] 3.2 Update `AGENTS.md`, `ctl-input/AGENTS.md`, `ctl-core/AGENTS.md`, `tasks.yaml` (`CTC-077`), and `.changeset/jsonc-and-config-discovery.md`.
  Verify: `mise run check:repo` passes cleanly.
