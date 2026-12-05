---
ctl-core: minor
---

Add declarative fixture handles (`FixtureDir`, `FixtureFile`), short macros (`fixtures!`, `fixture!`, `suite!`), and fluent staging helpers (`Suite::seed`, `Root::seed`, `Root::overlay`, `Root::maybe_overlay`, `Root::join`, `FixtureDir::git_repo`) to `ctl-fixture`, keeping `tempfile` as its sole dependency.
