# Tasks: Structured Rust Errors and Source Diagnostics

Queue row: [CTC-097][tasks].

## 1. Core Diagnostic Model and Renderer (`ctl-core`)

- [ ] 1.1 Add opt-in `diagnostics` Cargo feature backed by `annotate-snippets = "0.12.18"` (`default-features = false`) in [Cargo.toml][cargo-toml] and verify zero duplicate crate versions.
  Verify: `mise run deny` and `mise run check:features` pass on the Linux build host with zero warnings.
- [ ] 1.2 Implement `ctl_core::diagnostic` (`Severity`, `Diagnostic`, `LabeledSpan`, `SpanRole`, `DiagnosticRenderConfig`, `DiagnosticFormatter`, `DefaultDiagnosticFormatter`) using `bok::Builder` and `thiserror 2`.
  Verify: `INSTA_UPDATE=no mise run test` passes with `rstest` + `insta` snapshots covering plain, styled (`CLICOLOR_FORCE=1`), compact, width-80, and width-40 renders plus custom formatter localization.
- [ ] 1.3 Wire `Diagnostic` into `App` dispatch, [`ErrorBody`][model-rs] JSON serialization, and `CommandError` conversion without breaking existing JSON envelope snapshots.
  Verify: `INSTA_UPDATE=no mise run -c verify` passes all existing parity and envelope snapshot tests plus new `Diagnostic` JSON snapshots.
- [ ] 1.4 Measure `.text` delta of the `diagnostics` feature tier and record a tier budget in `[workspace.metadata.size.tiers]`.
  Verify: `mise run check:size` passes on the Linux build host with the measured `diagnostics` tier recorded.

## 2. `ctl-input` Source-Span Bridge

- [ ] 2.1 Add bounded opt-in source excerpt retention and byte spans to [`InputError`][input-error-rs] and `Problem`, plus `Input::without_source_context()` disable path.
  Verify: `INSTA_UPDATE=no mise run test` passes `rstest` + `insta` snapshots for YAML, TOML, and JSON invalid-input snippets and verifies zero retained buffer when disabled.
- [ ] 2.2 Bridge `InputError` to `Diagnostic` inside `ctl-core` with control/bidi escape sanitization and a secret-field span redaction hook so malformed config files safely render underlined source excerpts in human mode and keep existing `problems[]` in JSON mode.
  Verify: `INSTA_UPDATE=no mise run -c verify` passes with new integration snapshots in `crates/core/tests/it/` covering escape-sequence neutralization and secret masking.

## 3. Declarative Error Catalog and Downstream Rollout

- [ ] 3.1 Add a reference `src/assets/errors.toml` catalog compiled via `#[derive(bok::Defaults)]` for `ctl-core`'s built-in diagnostic codes and document the pattern in `docs/presentation.md`.
  Verify: `mise run doc` and `mise run check:docs` pass with zero warnings.
- [ ] 3.2 Pilot `diagnostics` in one CLI (`qctl` or `verctl`) on config and manifest validation errors, measuring release binary size before and after.
  Verify: consumer `INSTA_UPDATE=no mise run -c verify` passes with reviewed `insta` diagnostic snapshots and `.text` delta recorded in the PR body.
- [ ] 3.3 Add shared workspace `deny.toml` bans for `miette`, `snafu`, `color-eyre`, `ariadne`, and `codespan-reporting` and require `insta` snapshot tests for user-facing diagnostic output.
  Verify: workspace `deny` check rejects banned diagnostic crates and `openspec validate --all --strict` passes here.

[tasks]: ../../../tasks.yaml
[cargo-toml]: ../../../Cargo.toml
[model-rs]: ../../../crates/core/src/output/model.rs
[input-error-rs]: ../../../crates/input/src/error/input_error.rs
