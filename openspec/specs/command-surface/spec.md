# command-surface Specification

## Purpose

Define `CommandCatalog`, `CommandMeta`, `<cli> describe`, and `<cli> skill` so every CLI built on `ctl-core` derives human help, machine metadata, and agent skill docs from one declaration.

## Requirements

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

When feature `skill` is enabled and not disabled by `App::without_skill()`, `App` SHALL expose `skill [TOPIC] [--stub | --frontmatter | --full | --topics]` backed by `CommandCatalog` and `SkillDoc` (`App::skill`), replacing `SkillProse`.
It SHALL serve portable version-free stubs (`--stub`), compact live guides ending with a configurable sentinel, and on-demand topic guides with typo suggestions.

#### Scenario: Skill output updates automatically when a flag changes

- **WHEN** a CLI adds a `--strict` flag to `check` and runs `<cli> skill --full`
- **THEN** the emitted guide lists `strict` under `check` with its Clap help text without editing any Markdown template

#### Scenario: Thin stub stays independent of binary version

- **WHEN** a CLI renders `<cli> skill --stub` across two different binary versions
- **THEN** both outputs are byte-identical and carry valid `agentskills.io` frontmatter without binary version churn

#### Scenario: Live guide stays compact and ends with versioned sentinel

- **WHEN** a caller runs `<cli> skill` on a CLI with subcommands and version `1.2.3`
- **THEN** stdout contains the compact command summary table pointing to `describe` and `--help`, omits unconditional per-flag dumps, and ends with `[<bin>:skill] end of guide v1.2.3`

#### Scenario: Unknown skill topic suggests close match

- **WHEN** a caller runs `<cli> skill auht` on a CLI with topic `auth`
- **THEN** stderr reports an unknown topic with `did you mean \`auth\`?` and exits 2

### Requirement: Skill contract and stub drift verification

`SkillDoc::check` and `SkillDoc::check_stub` (and `App::verify_skill` / `App::verify_skill_stub`) SHALL validate `agentskills.io` six-field frontmatter, topic slug uniqueness, usage examples, complexity-scaled configurable line budgets (`SkillBudget`), and byte equality against committed stubs.

#### Scenario: Stale stub or over-budget guide fails verification

- **WHEN** a test runs `App::verify_skill_stub` against stale stub text or an over-budget guide
- **THEN** verification returns a `SkillCheckError` naming the `stub_drift` or `budget` violation

[ledger]: ../../../tasks.yaml
