## MODIFIED Requirements

### Requirement: Deterministic agent skill generation

When feature `skill` is enabled and not disabled by `App::without_skill()`, `App` SHALL expose `skill [TOPIC] [--stub | --frontmatter | --full | --topics]` backed by `CommandCatalog` and `SkillDoc` (`App::skill`), replacing `SkillProse`.
It SHALL serve portable version-free stubs (`--stub`), compact live guides ending with a configurable sentinel, and on-demand topic guides with typo suggestions.

#### Scenario: Skill output updates automatically when a flag changes

- **WHEN** a CLI adds a `--strict` flag to `check` and runs `<cli> skill --full`
- **THEN** the emitted guide lists `strict` under `check` with its Clap help text without editing any Markdown template

#### Scenario: Thin stub stays independent of binary version

- **WHEN** a CLI renders `<cli> skill --stub` across two different binary versions with unchanged `stub_version`
- **THEN** both outputs are byte-identical and carry valid `agentskills.io` frontmatter with `stub-version`

#### Scenario: Live guide stays compact and ends with versioned sentinel

- **WHEN** a caller runs `<cli> skill` on a CLI with subcommands and version `1.2.3`
- **THEN** stdout contains the compact command summary table pointing to `describe` and `--help`, omits unconditional per-flag dumps, and ends with `[<bin>:skill] end of guide v1.2.3`

#### Scenario: Unknown skill topic suggests close match

- **WHEN** a caller runs `<cli> skill auht` on a CLI with topic `auth`
- **THEN** stderr reports an unknown topic with `did you mean \`auth\`?` and exits 2

## ADDED Requirements

### Requirement: Skill contract and stub drift verification

`SkillDoc::check` and `SkillDoc::check_stub` (and `App::verify_skill` / `App::verify_skill_stub`) SHALL validate `agentskills.io` six-field frontmatter, topic slug uniqueness, usage examples, complexity-scaled configurable line budgets (`SkillBudget`), and byte equality against committed stubs.

#### Scenario: Stale stub or over-budget guide fails verification

- **WHEN** a test runs `App::verify_skill_stub` against stale stub text or an over-budget guide
- **THEN** verification returns a `SkillCheckError` naming the `stub_drift` or `budget` violation
