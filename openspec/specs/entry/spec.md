# entry Specification

## Purpose

How a consumer binary enters ctl-core: `App` owns parsing, help, rendering, and the exit code.

## Requirements

### Requirement: App is the only entry point

ctl-core SHALL expose `App` as the only way for a consumer binary to parse,
render help, run, and map a result to an exit code. It SHALL NOT expose a
second wrapper for any of those steps.

#### Scenario: A consumer main

- **WHEN** a consumer writes `fn main() -> ExitCode { App::<Cli>::new("toy").run(execute) }`
- **THEN** help, parsing, rendering, and the exit code all come from `App`

#### Scenario: The removed wrappers

- **WHEN** a consumer imports `ctl_core::run`, `ctl_core::run::go`, or `ctl_core::prelude::main_with_help`
- **THEN** the build fails with an unresolved import

### Requirement: GitHub Actions output writer and error annotations

ctl-core SHALL provide `github_actions::OutputWriter` for single-line and collision-free heredoc `$GITHUB_OUTPUT` entries, rejecting invalid names and guarding unterminated files.
When `GITHUB_ACTIONS=true`, `App` SHALL emit `::error::` annotations on stderr for non-machine failures (`!view.is_machine()`), keeping stdout empty and machine envelopes valid.

#### Scenario: Multiline output with delimiter collision

- **WHEN** a caller writes a value containing a newline and the default delimiter prefix through `OutputWriter`
- **THEN** `OutputWriter` picks a delimiter not present in the value and writes a valid `name<<DELIMITER` block

#### Scenario: Top-level failure in GitHub Actions

- **WHEN** `App` fails under `GITHUB_ACTIONS=true` in a non-machine format
- **THEN** stderr includes both the formatted error and an escaped `::error title=<bin>::<message>` annotation while stdout remains empty

#### Scenario: Top-level machine-format failure in GitHub Actions

- **WHEN** `App` fails under `GITHUB_ACTIONS=true` in a machine format such as `--json` or `--format csv`
- **THEN** stdout remains empty and stderr contains no `::error::` line
