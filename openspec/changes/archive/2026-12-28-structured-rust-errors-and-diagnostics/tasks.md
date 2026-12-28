# Tasks: Structured Rust Errors and Source Diagnostics

Queue row: [CTC-097][tasks].

## 1. Core Diagnostic Model and Renderer (`ctl-core`)

- [x] 1.1 Add opt-in `diagnostics` Cargo feature backed by `annotate-snippets = "0.12.18"` (`default-features = false`) in [Cargo.toml][cargo-toml] and verify zero duplicate crate versions.
  Verify: `mise run deny` and `mise run check:features` pass on the Linux build host with zero warnings.
  Note (2026-12-28T17:45Z): Added opt-in `diagnostics` feature in [Cargo.toml][cargo-toml] and [ctl-core Cargo.toml][core-cargo]; `mise run check:features`, `mise run check:tree`, `mise run deny`, `mise run deps`, and `cargo tree --no-default-features` passed on Linux with zero `annotate-snippets` in non-diagnostic tiers.
- [x] 1.2 Implement `ctl_core::diagnostic` (`Severity`, `Diagnostic`, `LabeledSpan`, `SpanRole`, `DiagnosticRenderConfig`, `DiagnosticFormatter`, `DefaultDiagnosticFormatter`) using `bok::Builder` and `thiserror 2`.
  Verify: `INSTA_UPDATE=no mise run test` passes with `rstest` + `insta` snapshots covering plain, styled (`CLICOLOR_FORCE=1`), compact, width-80, and width-40 renders plus custom formatter localization.
  Note (2026-12-28T17:45Z): Implemented [diagnostic.rs][diagnostic-rs] and submodules with `bok` derives and `thiserror 2`; `INSTA_UPDATE=no mise run test` and `mise run lint` passed on Linux with manually reviewed [unit snapshots][diag-snaps] covering plain, styled, compact, ASCII, no-graphics, width-80, width-40, and localized renders.
- [x] 1.3 Wire `Diagnostic` into `App` dispatch, [`ErrorBody`][model-rs] JSON serialization, and `CommandError` conversion without breaking existing JSON envelope snapshots.
  Verify: `INSTA_UPDATE=no mise run -c verify` passes all existing parity and envelope snapshot tests plus new `Diagnostic` JSON snapshots.
  Note (2026-12-28T17:45Z): Wired [app/run.rs][app-run], [output/render.rs][output-render], and [`ErrorBody`][model-rs]; all existing JSON envelope and parity suites plus [integration snapshots][it-snaps] passed `INSTA_UPDATE=no mise run test` on Linux.
- [x] 1.4 Measure `.text` delta of the `diagnostics` feature tier and record a tier budget in `[workspace.metadata.size.tiers]`.
  Verify: `mise run check:size` passes on the Linux build host with the measured `diagnostics` tier recorded.
  Note (2026-12-28T17:45Z): Measured `app,diagnostics` `.text` at `747861` bytes vs `app` `618597` bytes (`+129264` bytes) in [size.rs][size-rs], recorded in [Cargo.toml][cargo-toml], and verified all 17 tiers pass `mise run check:size` on Linux.

## 2. `ctl-input` Source-Span Bridge

- [x] 2.1 Add bounded opt-in source excerpt retention and byte spans to [`InputError`][input-error-rs] and `Problem`, plus `Input::without_source_context()` disable path.
  Verify: `INSTA_UPDATE=no mise run test` passes `rstest` + `insta` snapshots for YAML, TOML, and JSON invalid-input snippets and verifies zero retained buffer when disabled.
  Note (2026-12-28T17:45Z): Added `SourceExcerpt`, `Problem::span`, and `Input::with_source_context()` / `without_source_context()` in [`InputError`][input-error-rs] and [ctl-input][input-lib]; `INSTA_UPDATE=no mise run test` passed all TOML, YAML, JSON, and 256-byte cap cases in [source_context.rs][source-context].
- [x] 2.2 Bridge `InputError` to `Diagnostic` inside `ctl-core` with control/bidi escape sanitization and a secret-field span redaction hook so malformed config files safely render underlined source excerpts in human mode and keep existing `problems[]` in JSON mode.
  Verify: `INSTA_UPDATE=no mise run -c verify` passes with new integration snapshots in `crates/core/tests/it/` covering escape-sequence neutralization and secret masking.
  Note (2026-12-28T17:45Z): Implemented [bridge.rs][bridge-rs] and [sanitize.rs][sanitize-rs] with `SecretFieldMatcher`; `INSTA_UPDATE=no mise run test` passed manually reviewed [diagnostics.rs][it-diag] snapshots verifying ANSI/bidi escaping and `<redacted>` masking across built-in and custom secret fields.

## 3. Declarative Error Catalog and Downstream Rollout

- [x] 3.1 Add a reference `src/assets/errors.toml` catalog compiled via `#[derive(bok::Defaults)]` for `ctl-core`'s built-in diagnostic codes and document the pattern in `docs/presentation.md`.
  Verify: `mise run doc` and `mise run check:docs` pass with zero warnings.
  Note (2026-12-28T17:45Z): Added [errors.toml][errors-toml], [catalog.rs][catalog-rs], and section in [presentation.md][presentation-md]; `mise run doc`, `mise run test:doc`, and `mise run check:docs` passed with zero warnings.
- [x] 3.2 Pilot `diagnostics` in one CLI (`qctl` or `verctl`) on config and manifest validation errors, measuring release binary size before and after.
  Verify: consumer `INSTA_UPDATE=no mise run -c verify` passes with reviewed `insta` diagnostic snapshots and `.text` delta recorded in the PR body.
  Note (2026-12-28T23:05Z): Piloted `diagnostics` in [qctl PR 249][qctl#249] ([d42d5a1][qctl-d42d5a1]) on `ctl-core` `0.9.0-rc.24` (shipped via [PR 502][ctl-core#502] and [PR 503][ctl-core#503]); Linux x86_64 `lint`, `test`, `test:doc`, `doc`, `deny`, and CI `Verify` passed with 5 reviewed `insta` snapshots, and stripped release `.text` measured `4,174,086` B vs `4,027,798` B (`+146,288` B, `+3.63%`; binary `5,979,944` B vs `5,801,144` B, `+178,800` B).
- [x] 3.3 Add shared workspace `deny.toml` bans for `miette`, `snafu`, `color-eyre`, `ariadne`, and `codespan-reporting` and require `insta` snapshot tests for user-facing diagnostic output.
  Verify: workspace `deny` check rejects banned diagnostic crates and `openspec validate --all --strict` passes here.
  Note (2026-12-28T17:45Z): Synced [deny.toml][deny-toml] to template release `v0.0.262` banning `snafu`, `color-eyre`, `ariadne`, `codespan-reporting`, and scoping `miette` to test-only `kdl`; `mise run deny` and `openspec validate --all --strict` passed.

[tasks]: ../../../../tasks.yaml
[cargo-toml]: ../../../../Cargo.toml
[core-cargo]: ../../../../crates/core/Cargo.toml
[model-rs]: ../../../../crates/core/src/output/model.rs
[input-error-rs]: ../../../../crates/input/src/error/input_error.rs
[input-lib]: ../../../../crates/input/src/lib.rs
[diagnostic-rs]: ../../../../crates/core/src/diagnostic.rs
[bridge-rs]: ../../../../crates/core/src/diagnostic/bridge.rs
[sanitize-rs]: ../../../../crates/core/src/diagnostic/sanitize.rs
[catalog-rs]: ../../../../crates/core/src/diagnostic/catalog.rs
[errors-toml]: ../../../../crates/core/src/assets/errors.toml
[app-run]: ../../../../crates/core/src/app/run.rs
[output-render]: ../../../../crates/core/src/output/render.rs
[size-rs]: ../../../../crates/core/examples/size.rs
[presentation-md]: ../../../../docs/presentation.md
[diag-snaps]: ../../../../crates/core/src/diagnostic/snapshots/ctl_core__diagnostic__tests__diagnostic_plain_width_80.snap
[it-snaps]: ../../../../crates/core/tests/it/snapshots/it__diagnostics__app_diag_direct_json.snap
[it-diag]: ../../../../crates/core/tests/it/diagnostics.rs
[source-context]: ../../../../crates/input/tests/it/source_context.rs
[deny-toml]: ../../../../deny.toml
[qctl#249]: https://github.com/victor-software-house/qctl/pull/249
[qctl-d42d5a1]: https://github.com/victor-software-house/qctl/commit/d42d5a1862dacf24d1fff538257073caa89a9bb5
[ctl-core#502]: https://github.com/victor-software-house/ctl-core/pull/502
[ctl-core#503]: https://github.com/victor-software-house/ctl-core/pull/503
