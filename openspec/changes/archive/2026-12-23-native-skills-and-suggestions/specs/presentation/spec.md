## ADDED Requirements

### Requirement: Dedicated agent help footer on long help

`ctl-core` SHALL render `AgentHelp` as its own dedicated section (default heading `Agent`) after `Examples` rather than inside `Examples`.
By default it SHALL appear on root `--help` (`AgentHelpPlacement::LongOnly`) when configured via `App::agent_help` or automatically when built-in `skill` is active, keeping `-h` compact, and `App::without_agent_help` SHALL disable it.

#### Scenario: Long help renders Agent section apart from Examples

- **WHEN** a CLI sets `after_help` examples and enables built-in `skill` or `App::agent_help`
- **THEN** `--help` renders separate `Examples` and `Agent` sections while `-h` omits the `Agent` section by default

### Requirement: Global did-you-mean suggestions on parse and built-in errors

Without enabling `clap/suggestions`, `App` SHALL suggest close visible subcommands (including active built-in verbs `describe`, `skill`, `man`, and `mcp`), long flags, and enumerated values on `InvalidSubcommand`, `UnknownArgument`, and `InvalidValue` errors in both pretty stderr and `ParseFailure` JSON fields, unless disabled via `App::without_suggestions` or already populated by Clap.
Built-in `describe` and `man` unknown-command errors SHALL include close command suggestions as well.

#### Scenario: Typo on subcommand or built-in verb suggests close match

- **WHEN** a CLI with `status` and built-in `skill` runs `<cli> skil` or `<cli> statuz --format json`
- **THEN** pretty stderr suggests `skill`, JSON stderr populates `error.parse.suggested_subcommands` with `["status"]`, and both exit 2

#### Scenario: Typo on flag suggests close flag without false positives

- **WHEN** a CLI runs `<cli> show --formaz json` versus `<cli> show --bogus`
- **THEN** `--formaz` suggests `--format` while `--bogus` emits no suggestion
