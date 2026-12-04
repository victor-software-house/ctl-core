# Design

## Decisions

### 1. Share the built-in JSON scanner with a private `Dialect` enum

The JSONC format shares `ctl-input/src/json/scan.rs` and `json.rs` via a private `Dialect { Json, Jsonc }` gated per feature.

Alternative considered: adding an external JSONC crate (`jsonc-parser` or `json5`).
Rejected because an external parser brings transitive dependencies, does not emit `ctl-input`'s located `tree::Node` directly, and cannot enforce `max_depth` and `max_nodes` before allocation.
Sharing the existing iterative scanner keeps `input-jsonc` dependency-free, keeps `input-json` binary size unchanged when `jsonc` is off, and preserves exact line and column spans across multiline comments.

### 2. Support only `//`, `/* ... */`, and trailing commas in JSONC

JSONC follows the VS Code JSON with Comments convention: RFC 8259 plus `//` line comments, `/* ... */` block comments, and trailing commas before `]` or `}`.
Unclosed block comments fail with an exact span at the opening `/*`.
Double commas (`[1,,]`), leading commas (`[,]`), single-quoted strings, and unquoted keys remain syntax errors.

Alternative considered: accepting JSON5 (unquoted keys, single quotes, hex numbers).
Rejected because `.jsonc` editors and JSON Schema tooling expect standard JSON keys and values with comments and trailing commas, not JavaScript literal syntax.

### 3. Uniform `.config/<stem>.<ext>` discovery with conflict refusal

`CONFIG_DIR` is `".config"`.
`Formats::discover(dir, stem)` checks every extension registered in the `Formats` registry plus disabled built-in extensions.
When zero files match, it returns `Ok(None)`.
When one file matches, it validates the extension via `Formats::of` so a disabled built-in format reports the required Cargo feature instead of appearing absent.
When two or more files match (such as `.config/ver.toml` and `.config/ver.yaml`), it refuses the load naming every matching path.

Alternative considered: picking the first matching file in priority order (TOML beats YAML).
Rejected because silently ignoring a stale `.config/ver.yaml` beside `.config/ver.toml` hides user edits and causes confusing configuration drift.

### 4. TOML first in `Formats::builtin()` and all four formats under `input`

`Formats::builtin()` registers `TOML`, `YAML`, `JSON`, `JSONC` in that order.
`Formats::open_config` uses the first extension of the first registered format (`toml` by default) to name the missing file path while preserving `io::ErrorKind::NotFound` on `InputError::io_failure`.
`ctl-core`'s `input` feature enables all four built-in formats with `validate`, so every ctl CLI supports all four out of the box.
Consumers wanting a smaller binary still opt into individual `input-toml`, `input-yaml`, `input-json`, or `input-jsonc` features.

Alternative considered: keeping `input` as YAML-only and requiring every consumer CLI to list four features.
Rejected because every ctl CLI accepts the same four config formats under `.config/`; repeating four feature names in every consumer invites drift.

### 5. Format-agnostic `.config/input.<ext>` repository limits

`REPO_FILE` moves to `.config/input.toml`, and `use_repo_limits(root)` discovers `.config/input.<ext>` through `Formats::builtin().discover` regardless of which format features are enabled.
`Loosened` gains `file: String` so warnings report the actual discovered path (such as `.config/input.jsonc`).
`Raise::InTool` is removed because every format build now reads `.config/input.<ext>`.

Alternative considered: keeping `.ctl/input.yaml` or gating `use_repo_limits` on `feature = "yaml"`.
Rejected because TOML-only or JSONC-only builds could not override limits in a repository, and `.ctl/` is retired across the ctl family.
