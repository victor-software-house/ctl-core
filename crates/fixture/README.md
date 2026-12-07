# ctl-fixture

Temporary fixture trees, committed fixture handles, and declarative git repositories for Rust integration tests.

`ctl-fixture` is a leaf crate with `tempfile` as its only dependency.
Consumers take it as a dev-dependency without pulling the rest of `ctl-core`.

## What it provides

- `fixtures!`, `fixture!`, `FixtureDir`, and `FixtureFile`, which open committed real-extension fixture files and directories under `<crate>/tests/fixtures/` without repeating `env!("CARGO_MANIFEST_DIR")`.
- `suite!`, `Suite`, and `Root`, which own temporary directories per test and per scenario, stage committed trees with `seed`, `overlay`, `maybe_overlay`, and `copy_fixture_dir`, read files back with `read` and `read_bytes`, join bounded paths with `join`, and delete files or folders with `remove`.
- `cli_command`, `scrub_env`, `SCRUBBED_ENV_VARS`, `FORCED_COLOR_ENV`, `assert_no_ansi_bytes`, and `run_json_under_forced_color`, which launch CLI subprocesses with ambient colour, `COLUMNS`, `GITHUB_ACTIONS`, and `CTL_CORE_*` variables removed and verify JSON output stays free of ANSI escape bytes under `CLICOLOR_FORCE=1`.
- Behind the opt-in `git` feature, `TestRepo`, `GitScenario`, `BuiltRepo`, and `FixtureDir::git_repo`, which initialize isolated git repositories and materialize numbered real-extension commit directories or fluent step chains returning named commit SHAs.

## Example

```rust
use ctl_fixture::{fixture, fixtures, suite};

let tree = fixtures!("tree");
let suite = suite!();
let root = suite.seed("one", &tree);

assert!(root.join("notes.md").starts_with(root.path()));
assert_eq!(root.read("notes.md"), fixture!("tree/notes.md").text());
```

## Features

| Feature | Adds |
|:--|:--|
| `git` | `TestRepo`, `GitScenario`, `BuiltRepo`, and `FixtureDir::git_repo` using the system `git` binary |

Default features are empty and depend only on `tempfile`.

## Documentation

The API reference is on [docs.rs](https://docs.rs/ctl-fixture).

## License

MIT.
