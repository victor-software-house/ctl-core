---
ctl-core: minor
---

Move repository configuration discovery to `.config/` with TOML as the default format.

- Add `ctl_core::input::ConfigLocator` and `CONFIG_DIR` (`".config"`) to locate `.config/<name>.<ext>` with optional repo-root `<name>.<ext>` fallback, explicit path overrides, TOML-first ordering, and strict ambiguity rejection across competing files.
- Move `REPO_FILE` and `use_repo_limits` from `.ctl/input.yaml` to `.config/input.toml` (falling back to `.config/input.yaml` or `.config/input.json` when TOML is disabled) and enable `use_repo_limits` across every `input-*` format feature.
