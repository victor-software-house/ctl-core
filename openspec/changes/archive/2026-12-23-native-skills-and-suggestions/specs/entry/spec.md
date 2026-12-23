## ADDED Requirements

### Requirement: Agent environment detection and exit-2 error help

`ctl-core` SHALL detect agent shells from standard environment variables with zero subprocesses (`ctl_core::agent`), honouring `CTL_NO_AGENT_MODE`, `<ENV_PREFIX>_NO_AGENT_MODE`, and library overrides (`App::agent_mode`, `App::without_agent_mode`).
When agent mode is active and `App` handles a non-machine exit-2 parse error, stderr SHALL include the targeted command's summary help after the parse error; exit-0 runs and machine formats SHALL remain unchanged.

#### Scenario: Agent receives targeted help on usage error

- **WHEN** `AI_AGENT=1` is set and a caller runs `<cli> show --bogus` in pretty mode
- **THEN** stderr contains both the parse error and the `show` command's help, stdout stays empty, and the command exits 2

#### Scenario: Agent opt-out and machine format stay clean

- **WHEN** `AI_AGENT=1` is set alongside `CTL_NO_AGENT_MODE=1` or `--format json`
- **THEN** stderr contains no appended help block
