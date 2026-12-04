# Design: `.config/` configuration discovery and `.config/input.toml` repository limits

This design covers [CTC-077][ledger] and extends [`ctl-input`][ctl-input-lib].

## 1. `ConfigLocator` for `.config/<name>.<ext>` and optional root configs

1. `CONFIG_DIR` is `".config"`.
2. `ConfigLocator::new(name)` searches `<root>/.config/<name>.<ext>` for every extension registered in `default_formats()`, checking `"toml"` first when present, followed by the remaining registered extensions in registry order.
3. Optional single-file root discovery is off by default and enabled with `ConfigLocator::allow_root(true)`, which adds `<root>/<name>.<ext>` after the `.config/` candidates.
4. `ConfigLocator::dir(dir)` overrides `CONFIG_DIR`; passing an empty string disables the subdirectory lookup so only `<root>/<name>.<ext>` candidates remain when `allow_root(true)` is set.
5. `ConfigLocator::formats(formats)` overrides `default_formats()`.
6. Candidate probing uses `fs::symlink_metadata` so broken symlinks at a candidate path are surfaced as errors on open rather than treated as missing files.
   `ErrorKind::NotFound` and `ErrorKind::NotADirectory` mean the candidate is absent; any other I/O error returns `InputError::unread`.
7. Zero matches return `Ok(None)`.
   One match returns `Ok(Some(path))`.
   Two or more matches (across locations, across formats, or across aliases such as `.yaml` and `.yml`) return `InputError` listing every conflicting path relative to `root` and instructing the user to keep only one.
8. `ConfigLocator::resolve(root, explicit)` and `ConfigLocator::open_or_explicit(root, explicit)` provide the override path for `--config` and `<TOOL>_CONFIG`: when `explicit` is `Some(path)`, the locator uses `path` directly without searching candidates or raising ambiguity errors.

### 1.1 Alternatives considered

- **Silent precedence where `.config/<name>.toml` beats `<name>.toml`:** hides stale files and causes operators to edit an ignored config file.
  Strict ambiguity rejection forces one authoritative file per repository.
- **Keep `.ctl/` as a fallback path:** violates the repository rule against migration aliases and keeps two directories alive indefinitely.

## 2. Format-independent `.config/input.toml` repository limits

1. `REPO_FILE` is `".config/input.toml"` when `toml` is enabled, `".config/input.yaml"` when `toml` is off and `yaml` is enabled, and `".config/input.json"` when only `json` is enabled.
2. `use_repo_limits(root)` calls `ConfigLocator::new("input").open(root)?` with `allow_root(false)` so repository limits live only under `.config/` and support every enabled format while rejecting conflicting `.config/input.*` files.
3. `Limits::loosened`, `Loosened`, `REPOSITORY`, `Raise::InRepository`, and `Raise::InProcess` compile in every `ctl-input` format build (`toml`, `yaml`, `json`).
   YAML-only fields in `Limits::loosened` remain gated on `#[cfg(feature = "yaml")]`.
4. `Raise::InTool` is removed because every format build reads repository limits and reports `raise limits.<field> in <REPO_FILE>`.
5. `use_repo_limits` stays opt-in at CLI startup; calling `set_default_limits` or `Input::limits` overrides process and per-call tiers as before, and passing a directory without `.config/input.*` resets the repository tier to `Limits::NONE`.

### 2.1 Alternatives considered

- **Gate `REPO_FILE` and `use_repo_limits` on `feature = "toml"` only:** would break `yaml`-only and `json`-only builds and keep feature-specific `Raise::InTool` branching.
  Routing `use_repo_limits` through `ConfigLocator` eliminates format asymmetry across every build.

[ledger]: ../../../tasks.yaml
[ctl-input-lib]: ../../../ctl-input/src/lib.rs
