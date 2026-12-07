# Single-source command catalog, describe, and skill

## Purpose

Define `CommandCatalog`, `CommandMeta`, `<cli> describe`, and `<cli> skill` so every CLI built on `ctl-core` derives human help, machine metadata, and agent skill docs from one declaration.

## ADDED Requirements

### Requirement: Single-source command catalog

`ctl-core` SHALL build a `CommandCatalog` from `App`'s Clap command tree and optional `CommandMeta` annotations, reusing the key and schema rules of `App::input_schema` ([CTC-070][ledger]).

#### Scenario: Catalog reflects Clap arguments and CommandMeta hints

- **WHEN** a command defines `--limit <u32>` with default `20` and `CommandMeta::read_only(true)`
- **THEN** `App::catalog()` includes that command with `limit` typed as integer, default `20`, and `hints.read_only == true`

### Requirement: Built-in describe verb

When feature `describe` is enabled and not disabled by `App::without_describe()`, `App` SHALL expose `describe [path...]` returning a `Present + Serialize` catalog rendered through `View`.

#### Scenario: Subcommand JSON description filters to one command

- **WHEN** a caller runs `<cli> describe queue add --format json`
- **THEN** stdout contains valid JSON describing only `queue add`, its input schema, hints, and error kinds

### Requirement: Deterministic agent skill generation

When feature `skill` is enabled and not disabled by `App::without_skill()`, `App` SHALL expose `skill` writing a deterministic Markdown `SKILL.md` document generated from `CommandCatalog` and optional `SkillProse`.

#### Scenario: Skill output updates automatically when a flag changes

- **WHEN** a CLI adds a `--strict` flag to `check` and runs `<cli> skill`
- **THEN** the emitted `SKILL.md` lists `--strict` under `check` with its Clap help text without editing any Markdown template

[ledger]: ../../../../../../tasks.yaml
