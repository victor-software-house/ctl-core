---
ctl-core: minor
---

Extract test fixtures into the standalone `ctl-fixture` leaf crate with `copy_fixture_dir`, `remove`, and an opt-in `git` feature.

- Add the `ctl-fixture` workspace crate depending only on `tempfile` in default features, exposing `Suite` and `Root` (`dir`, `file`, `copy_fixture_dir`, `copy_fixture_dir_to`, `read`, `read_bytes`, `exists`, `remove`).
- Add the opt-in `git` feature to `ctl-fixture` exposing `TestRepo`, `GitScenario`, and `BuiltRepo` to materialize numbered real-extension commit folders or fluent step chains returning named commit SHAs.
- Re-export `ctl-fixture` as `ctl_core::fixture` behind `ctl-core`'s `fixture` feature so existing callers keep working while consumers can depend on `ctl-fixture` alone in `[dev-dependencies]`.
