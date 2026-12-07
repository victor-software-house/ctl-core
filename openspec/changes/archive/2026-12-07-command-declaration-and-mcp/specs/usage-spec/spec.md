# Usage spec alignment with CommandCatalog

## Purpose

Keep `--usage-spec` hidden-command visibility and argument metadata aligned with `CommandCatalog`.

## ADDED Requirements

### Requirement: Usage spec shares CommandCatalog visibility

When `CommandCatalog` is present, `--usage-spec` SHALL omit any command whose `Exposure.usage_spec` is `false` (which defaults to `false` whenever the Clap command is marked hidden) and read descriptions, defaults, and choices from the same `CommandCatalog` metadata used by `describe`, `skill`, and `mcp`.

#### Scenario: Hidden internal command stays absent from usage-spec and describe

- **WHEN** a command is marked hidden in Clap (defaulting `Exposure.usage_spec` and `Exposure.describe` to `false`)
- **THEN** neither `<cli> --usage-spec` nor `<cli> describe --format json` lists it
