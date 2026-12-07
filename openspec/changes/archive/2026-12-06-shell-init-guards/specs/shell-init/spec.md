# Spec Delta

## Purpose

Extend `shell-init` so a `Hook` can declare flag or multi-word arguments and multiple environment guards while keeping `Hook::new` unchanged.

## ADDED Requirements

### Requirement: A hook accepts plain command arguments including flags

`Hook::command(bin, args)` and `Hook::arg(arg)` SHALL accept plain words of ASCII letters, digits, `-`, and `_`.
Each word SHALL start with a letter, digit, or `-`, and contain a letter or digit.
Otherwise they SHALL return `HookError::Bin` or `HookError::Arg` naming the rejected word.

#### Scenario: A flag argument is accepted

- **WHEN** `Hook::command("toy-cli", ["--startup"])` runs
- **THEN** it succeeds and renders `command toy-cli --startup` in bash, zsh, and fish

#### Scenario: Shell syntax in an argument is rejected

- **WHEN** `Hook::command("toy-cli", ["--startup;id"])` runs
- **THEN** it returns `HookError::Arg("--startup;id")`

### Requirement: A hook composes environment guards in order

`Hook::require_set(variable)`, `Hook::require_equals(variable, expected)`, and `Hook::require_unset(variable)` SHALL append environment checks evaluated in order before checking `PATH`.
An invalid variable SHALL return `HookError::Variable`, and an invalid `expected` value SHALL return `HookError::Expected`.

#### Scenario: Equal, set, and unset guards run only when all match

- **WHEN** bash, zsh, or fish loads a hook requiring `TOY_TERM == rex`, `TOY_BLOCK` set, and `TOY_IDE` unset, with `TOY_TERM=rex`, `TOY_BLOCK=block-1`, and `TOY_IDE` unset
- **THEN** `toy-cli` runs once with `--startup`

#### Scenario: A mismatched equals guard skips the hook

- **WHEN** bash, zsh, or fish loads that hook with `TOY_TERM=vscode` and `TOY_BLOCK=block-1`
- **THEN** `toy-cli` never runs and prints no error

#### Scenario: A set forbidden variable skips the hook

- **WHEN** bash, zsh, or fish loads that hook with `TOY_TERM=rex`, `TOY_BLOCK=block-1`, and `TOY_IDE=ide-term`
- **THEN** `toy-cli` never runs and prints no error

#### Scenario: An invalid expected value is rejected

- **WHEN** `Hook::command("toy-cli", ["--startup"])?.require_equals("TOY_TERM", "rex*")` runs
- **THEN** it returns `HookError::Expected("rex*")`

### Requirement: Guarded multi-argument scripts pass shell checks and snapshots

Every script rendered from `Hook::command` with guards SHALL pass `bash -n`, `shellcheck --shell=bash --enable=all` with no exclusions, `zsh -f -n`, and `fish --no-config -n`, and SHALL match its committed insta snapshot.

#### Scenario: Guarded bash script passes shellcheck

- **WHEN** the guarded hook renders for bash
- **THEN** `bash -n` and `shellcheck --shell=bash --enable=all` exit 0 with nothing excluded
