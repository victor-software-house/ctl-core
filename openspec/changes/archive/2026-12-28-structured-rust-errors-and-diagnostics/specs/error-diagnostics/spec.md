# Error Diagnostics Specification

## Purpose

Define the opt-in structured diagnostic model, source-span terminal renderer, JSON envelope mapping, and pluggable formatter contract for `ctl-core`.

## ADDED Requirements

### Requirement: Structured Diagnostic Model

The `ctl-core` crate SHALL expose a `Diagnostic` type behind the opt-in `diagnostics` Cargo feature carrying `Severity`, stable dot-namespaced `code`, `title`, optional `exit_code`, zero or more `LabeledSpan` items, `notes`, `helps`, and `causes`.

#### Scenario: Construct a diagnostic with span, note, and help

- **WHEN** a caller builds a `Diagnostic` with `Severity::Error`, code `"ctl.input.unknown_key"`, primary span `12..19` on `config.toml`, note `"allowed keys: host, port"`, and help `"rename or remove the unknown key"`
- **THEN** every field is accessible structurally without parsing rendered text and `exit_code` defaults to `NonZeroU8::MIN`

### Requirement: Source-Span Terminal Rendering

When `diagnostics` is enabled and output format is human terminal, `ctl-core` SHALL render `Diagnostic` values through `annotate-snippets` using `ctl-core`'s active `anstyle` theme, terminal width, and color mode.

#### Scenario: Render styled diagnostic at width 80 with color enabled

- **WHEN** a `Diagnostic` with source text and primary span `12..19` renders with `CLICOLOR_FORCE=1` at terminal width `80`
- **THEN** stderr displays the error header with code, file origin (`config.toml:line:col`), underlined source excerpt wrapped to `80` columns, note, and help lines styled via `anstyle`

#### Scenario: Render plain diagnostic with NO_COLOR set

- **WHEN** the same `Diagnostic` renders with `NO_COLOR=1` or `--color never` at terminal width `80`
- **THEN** stderr contains the identical source excerpt, underlines, notes, and help lines with zero ANSI escape sequences (`\x1b`)

#### Scenario: Compact render override suppresses source excerpt

- **WHEN** a caller selects `DiagnosticRenderConfig::compact()` on a `Diagnostic` carrying source text
- **THEN** stderr renders the single-line summary, notes, and help without printing source-code lines

### Requirement: Structured JSON Envelope Compatibility

When output format is JSON (`--json`), `ctl-core` SHALL serialize `Diagnostic` metadata into [`ErrorBody`][model-rs] without breaking existing fields (`bin`, `message`, `kind`, `causes`, `problems`, `usage`, `parse`) and without embedding ANSI escapes.

#### Scenario: Serialize diagnostic in JSON mode

- **WHEN** a CLI returns a `Diagnostic` with code `"ctl.input.unknown_key"`, one `LabeledSpan`, and one help entry under `--json`
- **THEN** stdout emits valid JSON where `error.kind` equals `"ctl.input.unknown_key"`, `error.message` holds the plain title, and source problem coordinates populate `error.problems`

### Requirement: Deferred Localization Formatter

`ctl-core` SHALL expose a `DiagnosticFormatter` trait allowing callers to resolve or localize `title`, `label`, `note`, and `help` text from `Diagnostic::code` before terminal or JSON rendering.

#### Scenario: Custom formatter overrides default catalog wording

- **WHEN** a caller registers a custom `DiagnosticFormatter` on `App` mapping `"ctl.input.unknown_key"` to custom text
- **THEN** both plain terminal rendering at width `80` and `--json` output emit the formatter's resolved message while preserving `code` and span positions

### Requirement: InputError Source Bridge

When `diagnostics` is enabled and [`InputError`][input-error-rs] retains source context, `ctl-core` SHALL sanitize control and bidi characters in excerpts, redact spans of secret-tagged fields, and convert `InputError` into a `Diagnostic` with one `LabeledSpan` per problem.

#### Scenario: Refused TOML config renders underlined span

- **WHEN** `ctl-input` parses invalid `config.toml` with source context enabled and returns `InputError` at `--color never` width `80`
- **THEN** `App` renders the failing line excerpt with caret underline, field breadcrumb, and message

#### Scenario: Source excerpt strips control escapes and redacts secrets

- **WHEN** a refused config line contains an ANSI escape sequence (`\x1b[31m`) or a field marked secret
- **THEN** the rendered excerpt replaces control and bidi characters with visible placeholders, masks secret spans before formatting, and emits zero raw `\x1b` escapes from input text

### Requirement: Zero Feature-Off Overhead

When the `diagnostics` Cargo feature is disabled, `ctl-core` SHALL NOT link `annotate-snippets` and existing feature tiers SHALL stay byte-identical.

#### Scenario: Build ctl-core without diagnostics feature

- **WHEN** `cargo tree --locked -p ctl-core --no-default-features` runs
- **THEN** `annotate-snippets` does not appear in the resolved dependency graph

[model-rs]: ../../../../../../crates/core/src/output/model.rs
[input-error-rs]: ../../../../../../crates/input/src/error/input_error.rs
