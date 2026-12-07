# Tasks

## 1. Extend `Hook` and `HookError`

- [x] 1.1 Add `Hook::command`, `Hook::arg`, `Hook::require_set`, `Hook::require_equals`, `Hook::require_unset`, `HookError::Arg`, and `HookError::Expected` in [`crates/core/src/shell_init.rs`][shell-init], keeping `Hook::new` byte-identical.
  Verify: unit validation tests and existing snapshots pass under `mise run test`.
  Evidence (2026-12-02 UTC): implemented in [`crates/core/src/shell_init.rs`][shell-init]; 19/19 `shell_init` tests passed in an ephemeral Linux devbox.
- [x] 1.2 Document the new methods and error variants in rustdoc (`# Errors`) and [`crates/core/AGENTS.md`][crate-agents].
  Verify: `mise run doc` and `mise run check:docs` pass in CI.
  Evidence (2026-12-02 UTC): documented in [`crates/core/src/shell_init.rs`][shell-init] and [`crates/core/AGENTS.md`][crate-agents]; awaiting CI `verify:doc`.

## 2. Snapshots, shell checks, and pseudo-terminal tests

- [x] 2.1 Add snapshot tests (`guarded_bash`, `guarded_zsh`, `guarded_fish`) and pseudo-terminal execution tests covering `require_equals`, `require_set`, `require_unset`, and flag arguments in [`crates/core/tests/shell_init.rs`][shell-init-tests].
  Verify: `mise run test` passes with `INSTA_UPDATE=no` across bash, zsh, fish, and `shellcheck --enable=all`.
  Evidence (2026-12-02 UTC): accepted snapshots with `INSTA_UPDATE=always` and passed all 19 tests under `INSTA_UPDATE=no` in an ephemeral Linux devbox.

## 3. Release fragment and CI gate

- [ ] 3.1 Add `.changeset/shell-init-guards.md` (`ctl-core: patch`) and verify `mise run verify`, `mise run deny:advisories`, `mise run semver`, and `cargo package --locked` pass in CI.
  Verify: all required CI checks pass on the pull request.

[shell-init]: ../../../../crates/core/src/shell_init.rs
[shell-init-tests]: ../../../../crates/core/tests/it/shell_init.rs
[crate-agents]: ../../../../crates/core/AGENTS.md
