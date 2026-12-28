# Proposal: Structured Rust Errors and Source Diagnostics

Queue row: [CTC-097][tasks].

## Motivation

Error design and terminal rendering are inconsistent across our Rust crates and CLIs:

1. Library crates mix typed `thiserror` enums, `anyhow::Error` strings, and ad-hoc `Display` prose, making machine matching and localization brittle.
2. [`ctl-core`][ctl-core-error] already carries structured [`ErrorBody`][error-body], [`CommandError`][command-error], and [`InputError`][input-error] models for JSON envelopes, while terminal errors still render flat single-line chains instead of source-span breadcrumbs, underlined labels, and help footers.
3. Adopting `miette 7.6.0` or `snafu 0.9.2` directly breaks our strict workspace `cargo-deny` (`multiple-versions = "deny"`) gate because `miette-derive` and `snafu-derive` pull `syn 2`, `miette` pulls `unicode-width 0.1`, and `miette/fancy` duplicates `anstyle`, `anstream`, and `ctl-term` via `owo-colors` and `supports-*`.
4. [`bok`][bok-repo] already proved `#![no_std]` structured errors with stable dot-namespaced codes and deferred formatters (`ParseEnumError`, `ParseEnumReason`, `ParseEnumFormatter`), demonstrating that error data and localized prose can stay cleanly decoupled.

We need one canonical, zero-duplicate-dependency error and diagnostic standard backed by opt-in `ctl-core` primitives so every library and CLI emits consistent machine codes, rich source diagnostics, and localizable messages.

## Changes

1. Define a three-layer error architecture across libraries, CLI diagnostics, and declarative catalogs in [design.md][design]:
   - Layer 1 (libraries): `thiserror 2` typed error enums/structs carrying structured fields, `source()` chains, stable dot-namespaced codes, and deferred formatters.
   - Layer 2 (`ctl-core` opt-in `diagnostics` feature): a structured `Diagnostic` model (`Severity`, stable `code`, optional `exit_code`, `SourceSpan`, primary/secondary `Label`s, `Note`, `Help`, `Suggestion`) feeding both terminal output via [`annotate-snippets`][annotate-snippets] (`0.12.18`, `anstyle 1` + `unicode-width 0.2`, zero proc-macros, adopted by `rustc` and `cargo`) and the existing [`ErrorBody`][error-body] JSON envelope and GitHub annotations.
   - Layer 3 (declarative catalogs): compile-time TOML error metadata (`src/assets/errors.toml` loaded via `bok::Defaults`, zero runtime parser) keyed by stable error code, paired with pluggable `DiagnosticFormatter` hooks for i18n.
2. Bridge [`InputError`][input-error] and [`CommandError`][command-error] into `Diagnostic` so config parse and validation failures automatically render source snippets when source text is available.
3. Track rollout tasks in [tasks.md][rfc-tasks] across `ctl-core`, downstream CLIs, and workspace lint guardrails.

## Capabilities

### New Capabilities

- `error-diagnostics`: Structured `Diagnostic` model, `annotate-snippets` terminal renderer bound to `ctl-core` theme/width/color settings, JSON envelope mapping, and `DiagnosticFormatter` i18n hook behind `ctl-core`'s opt-in `diagnostics` feature.

### Modified Capabilities

None. Existing `ctl-core` tiers remain byte-identical when `diagnostics` is disabled.

## Impact

- Adds opt-in `diagnostics` feature (`annotate-snippets 0.12.18`) to [Cargo.toml][cargo-toml] with zero duplicate crate versions and zero proc-macros.
- Extends [`ErrorBody`][error-body] additively (keeping existing JSON fields backward-compatible) and upgrades [`InputError`][input-error] terminal rendering when source text is attached.
- Establishes the reference architecture for consumer CLIs and workspace rules.

[tasks]: ../../../../tasks.yaml
[design]: design.md
[rfc-tasks]: tasks.md
[cargo-toml]: ../../../../Cargo.toml
[ctl-core-error]: ../../../../crates/core/src/app/error_body.rs
[command-error]: ../../../../crates/core/src/app/error_body/command_error.rs
[error-body]: ../../../../crates/core/src/output/model.rs
[input-error]: ../../../../crates/input/src/error/input_error.rs
[bok-repo]: https://github.com/victor-software-house/bok
[annotate-snippets]: https://docs.rs/annotate-snippets
