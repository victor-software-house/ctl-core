# Design: Structured Rust Errors and Source Diagnostics

Queue row: [CTC-097][tasks].

## Context

Our Rust workspaces enforce `multiple-versions = "deny"` in `cargo-deny`, `syn 3` across all proc-macros, `anstyle 1` + `anstream` + `unicode-width 0.2` for terminal output, minimal release binary size (`opt-level = "s"`), and strict `insta` snapshot testing for every rendered surface.

Today, [`ctl-core`][error-body-rs] separates structured JSON error fields ([`ErrorBody`][model-rs], [`InputProblem`][model-rs], [`ParseFailure`][model-rs]) from human text, while [`ctl-input`][input-error-rs] records line, column, and field paths for YAML, TOML, and JSON errors.
[`bok`][bok-repo] independently introduced `ParseEnumError` with stable machine codes (`"bok.enum_str.unknown_variant"`), zero-allocation typo suggestions, sanitized input previews, and a `ParseEnumFormatter` trait for locale-specific rendering.
However, terminal errors across CLIs still lack rich source-span breadcrumbs, multi-span labels, notes, and help lines, and error definitions across crates remain ad hoc.

## Goals and Non-Goals

Goals:

1. Provide `miette`-grade source breadcrumbs, underlined spans, notes, help text, and suggestions using `rustc` and `cargo`'s own visual language.
2. Keep error facts decoupled from English prose so JSON consumers, tests, and future i18n formatters read structured codes and fields instead of parsing sentences.
3. Introduce zero duplicate versions under `cargo-deny`, zero new proc-macro crates, and zero bytes for consumers that leave `diagnostics` disabled.
4. Keep error catalogs declarative (TOML compiled via `bok::Defaults`) instead of scattering hardcoded prose strings across source files.

Non-Goals:

1. Replacing `thiserror 2` for library error enums or forcing a single global error enum across unrelated crates.
2. Shipping runtime Fluent `.ftl` bundles or translation tables inside `ctl-core` itself.
3. Turning `ctl-core` into an unstructured backtrace printer like `color-eyre`.

## Decisions

### 1. Terminal snippet renderer: `annotate-snippets 0.12.18`

Use [`annotate-snippets`][annotate-snippets] (`0.12.18`, MSRV 1.88) behind a new opt-in `diagnostics` Cargo feature in `ctl-core`.

Why it wins:

1. Official Rust ecosystem standard: approved as the shared diagnostic renderer for both [`rustc`][rustc-goal] (`compiler-team#947`) and [`cargo`][cargo-issue] (`cargo#15944`).
2. Dependency alignment: depends only on `anstyle ^1.0.13` and `unicode-width ^0.2.2` (with optional `memchr`), all of which `ctl-core` already links. It adds zero proc-macros and zero duplicate crate versions.
3. Full feature parity with what CLIs need: `Level::Error`/`Warning`/`Info`/`Note`/`Help`, origins (`path:line:col`), multi-span primary/secondary `Annotation`s, inline code `Patch` suggestions, and `Renderer::plain()` / `Renderer::styled()` accepting our `ctl-term` `anstyle::Style` theme and terminal width.

Alternatives considered and rejected:

1. [`miette`][miette] (`7.6.0`, last updated 2025-04-27): `miette-derive` pulls `syn ^2.0.87` (fails `multiple-versions = "deny"` against `syn 3`), core `miette` pulls `unicode-width ^0.1.11` (conflicts with `unicode-width 0.2`), and `fancy` pulls `owo-colors`, `supports-color`, `supports-hyperlinks`, `supports-unicode`, and `textwrap`, duplicating `anstyle`/`ctl-term`/`ctl-layout`.
2. [`ariadne`][ariadne] (`0.6.0`): pulls `yansi` and `concolor`, duplicating `anstyle`, and diverges from `rustc`/`cargo` diagnostic styling.
3. [`codespan-reporting`][codespan-reporting] (`0.13.1`): depends on deprecated `termcolor` instead of `anstyle`.

Override and disable paths:

1. Disabled by default when `diagnostics` Cargo feature is off (zero extra code or dependencies).
2. At runtime, color obeys `NO_COLOR`, `CLICOLOR`, `CLICOLOR_FORCE`, and `--color <auto|always|never>`.
3. Callers can disable source excerpts and fall back to compact one-line rendering via `DiagnosticRenderConfig::compact()` or `--diagnostic-style compact` (planned override).

### 2. Three-layer error model: Domain Error -> `Diagnostic` -> Renderer

Model errors in three decoupled layers, inspired by [`rustc`'s `Diagnostic`/`Subdiagnostic` split][rustc-diag] and [`bok::ParseEnumError`][bok-repo]:

1. **Layer 1: Library domain errors (`thiserror 2`, `#![no_std]` capable).**
   Libraries expose typed `thiserror 2` enums or structs implementing `std::error::Error + Send + Sync + 'static`.
   Each variant carries structured data fields (invalid value, path, span, limit, inner `#[source]`) and a stable dot-namespaced code (`<crate>.<domain>.<reason>`, for example `"ctl.input.unknown_key"`).
   Libraries never return `anyhow::Error` or `String` in public signatures, and never discard causes with `map_err(|_| ...)`.
2. **Layer 2: CLI diagnostic report (`ctl_core::diagnostic::Diagnostic`).**
   A typed, `bok::Builder`-constructed report carrying:
   - `severity`: `Severity` (`Error`, `Warning`, `Note`, `Help`)
   - `code`: stable machine identifier (serialized as `kind` / `code`)
   - `title`: short lowercase summary sentence (no trailing period)
   - `exit_code`: optional `NonZeroU8` (default `1` for errors)
   - `spans`: zero or more `LabeledSpan` entries (`source`, byte/line-column range, `SpanRole::Primary | Secondary`, optional label)
   - `notes`: `Vec<String>` of factual context breadcrumbs
   - `helps`: `Vec<String>` of concrete recovery steps
   - `causes`: structured cause chain preserved from `Error::source()`
   - `url`: optional documentation link
   Conversion traits (`IntoDiagnostic` or `From<InputError>`, `From<CommandError>`) let handlers return rich errors cleanly through existing `App` dispatch.
3. **Layer 3: Deferred rendering and i18n (`DiagnosticFormatter`).**
   Generalize `bok::ParseEnumFormatter` to a `DiagnosticFormatter` trait on `ctl-core` that formats a `Diagnostic` from its structured `code` and arguments before handing the resolved strings to `annotate-snippets` (human terminal), `ErrorBody` (JSON envelope), or GitHub Actions annotations.
   The default formatter renders English catalog messages; callers requiring localization supply a Fluent, `rust-i18n`, or custom catalog formatter keyed by `code`.

Alternatives considered and rejected:

1. [`snafu`][snafu] (`0.9.2`): `snafu-derive` pulls `syn ^2.0`, failing `multiple-versions = "deny"`.
2. [`color-eyre`][color-eyre] (`0.6.5`): pulls `owo-colors`, `backtrace`, and `once_cell`; optimizes for unstructured developer stack traces rather than structured CLI envelopes and localization.
3. [`rootcause`][rootcause] (`0.13.0`): pulls `hashbrown`, `indexmap`, `triomphe`, and `rustc-hash` unconditionally, adding avoidable binary and dependency weight for leaf crates.
4. [`error-stack`][error-stack] (`0.8.0`): zero mandatory dependencies and `#![no_std]`-clean, making it a strong optional companion for deep application context trees if a binary outgrows `anyhow`, but it does not own terminal snippet rendering or `ctl-core`'s JSON envelope. Consumers may adopt `error-stack` optionally at the application layer without mandating it in `ctl-core`.

Override and disable paths:

1. Callers supply a custom `DiagnosticFormatter` on `App` to override default wording or localize output by `code`.
2. Setting `--json` bypasses terminal snippet rendering and emits the structured [`ErrorBody`][model-rs] envelope directly.

### 3. Declarative error catalogs via `bok::Defaults`

Static error metadata (`code`, `severity`, default `exit_code`, default `title`, default `help`, `docs_url`) lives in declarative TOML (`src/assets/errors.toml`) compiled into pure Rust constants via `#[derive(bok::Defaults)]` (`defaults-toml` feature, zero runtime parser bytes).

Why it wins:

1. Keeps prose out of control-flow code so reviewers, linters (`hakkiri`), and translators inspect one declarative file per crate.
2. Enforces code uniqueness and schema validity at compile time.
3. Pairs directly with `DiagnosticFormatter`: external locale files can override any entry by `code` without recompiling the binary.

Alternative considered: Hardcoding English `format!` strings and help tips inline in match arms or `#[error("...")]` attributes everywhere. That scatters copy across dozens of modules and makes catalog audits and translation extraction brittle.

Override and disable paths:

1. Simple library errors with 1-3 variants may keep concise `#[error("...")]` attributes via `thiserror 2` while still exposing a `code(&self) -> &'static str` method.
2. Consumers can override any catalog message at runtime via `DiagnosticFormatter`.

### 4. Bridge `ctl-input` and `CommandError`

Extend [`InputError`][input-error-rs] with an optional, bounded source-text snapshot (opt-in so non-snippet callers pay zero extra memory) and byte-span tracking alongside existing 1-based line/column fields.
When `diagnostics` is enabled and source text is present, `ctl-core` replaces control characters (C0/C1, ESC/OSC sequences, bidi overrides) in excerpts with visible placeholders, masks spans of secret-tagged fields via a redaction hook, and then renders each [`InputProblem`][model-rs] through `annotate-snippets` with file origin, underlined line span, field breadcrumb, and help note, while keeping `--json` output 100% schema-compatible.

Override and disable paths:

1. Passing `Input::without_source_context()` (or disabling `diagnostics`) keeps compact `name:line:col: field: message` output with zero retained source buffer.

### 5. Guardrails and Snapshot Discipline

1. Workspace `deny.toml` keeps `miette`, `snafu`, `color-eyre`, `ariadne`, and `codespan-reporting` out of new crates so no duplicate `syn 2`, `unicode-width 0.1`, or competing ANSI stacks creep in.
2. Every user-facing diagnostic in tests is locked with `rstest` + `insta` snapshots covering both plain terminal output and JSON envelope output (zero `.contains(...)` assertions on rendered error text).

## Risks and Trade-offs

1. **Binary size budget:** `annotate-snippets 0.12.18` adds formatting code when `diagnostics` is enabled. Measure `.text` delta on the `diagnostics` feature tier in `check:size` before flipping it on by default in any CLI.
2. **Source retention memory:** Holding full config files inside `InputError` could allocate for large inputs. Cap retained excerpt context around failing lines (for example, 4 KiB window or source-text opt-in) and measure in `ctl-input` tests.
3. **Incremental adoption:** Existing `anyhow` call sites continue to work unchanged; migration proceeds crate by crate starting with `ctl-core` and `ctl-input`.

[tasks]: ../../../../tasks.yaml
[error-body-rs]: ../../../../crates/core/src/app/error_body.rs
[model-rs]: ../../../../crates/core/src/output/model.rs
[input-error-rs]: ../../../../crates/input/src/error/input_error.rs
[bok-repo]: https://github.com/victor-software-house/bok
[annotate-snippets]: https://docs.rs/annotate-snippets
[rustc-goal]: https://goals.rust-lang.org/2025h1/annotate-snippets.html
[cargo-issue]: https://github.com/rust-lang/cargo/issues/15944
[rustc-diag]: https://rustc-dev-guide.rust-lang.org/diagnostics/diagnostic-structs.html
[miette]: https://docs.rs/miette
[ariadne]: https://docs.rs/ariadne
[codespan-reporting]: https://docs.rs/codespan-reporting
[snafu]: https://docs.rs/snafu
[color-eyre]: https://docs.rs/color-eyre
[rootcause]: https://docs.rs/rootcause
[error-stack]: https://docs.rs/error-stack
