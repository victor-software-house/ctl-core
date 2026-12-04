# ctl-fixture

Temporary fixture trees and declarative git repositories for Rust integration tests.

`ctl-fixture` is a leaf crate with `tempfile` as its only dependency.
Consumers take it as a dev-dependency without pulling the rest of `ctl-core`.

## What it provides

- `Suite` and `Root`, which own temporary directories per test file and per scenario, write nested files with `file`, stage committed real-extension fixture trees with `copy_fixture_dir`, read files back with `read` and `read_bytes`, and delete files or folders with `remove`.
- Behind the opt-in `git` feature, `TestRepo`, `GitScenario`, and `BuiltRepo`, which initialize isolated git repositories and materialize numbered real-extension commit directories or fluent step chains returning named commit SHAs.

## Example

```rust
use ctl_fixture::Suite;

let suite = Suite::new("example");
let root = suite.scenario("one");
let path = root.file("notes/a.md", "hello");

assert!(path.starts_with(root.path()));
assert_eq!(root.read("notes/a.md"), "hello");
```

## Features

| Feature | Adds |
|:--|:--|
| `git` | `TestRepo`, `GitScenario`, and `BuiltRepo` using the system `git` binary |

Default features are empty and depend only on `tempfile`.

## Documentation

The API reference is on [docs.rs](https://docs.rs/ctl-fixture).

## License

MIT.
