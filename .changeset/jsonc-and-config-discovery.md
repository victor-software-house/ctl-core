---
"ctl-core": patch!
---

Add built-in JSONC (`input-jsonc` / `ctl_input::JSONC`) and uniform `.config/<stem>.<ext>` discovery (`CONFIG_DIR`, `Formats::discover`, `Formats::open_config`, `Input::discover_config`, `Input::open_config`) with TOML as the default format:

- `Formats::builtin()` now orders `toml`, `yaml`, `jsonc`, `json` and `ctl-core`'s `input` feature enables all four formats alongside `validate` (each format remains individually opt-in).
- `REPO_FILE` moves from `.ctl/input.yaml` to `.config/input.toml`, `use_repo_limits` discovers `.config/input.<ext>` across all enabled formats, `Loosened` gains `file: String` naming the discovered file, and `Raise::InTool` is removed.
