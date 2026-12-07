# fixture-tree Specification

## Purpose

Temporary file trees for integration tests: one suite directory per test file and a scenario per case.
A scenario cannot outlive its suite.
Each file takes one call.

## Requirements

### Requirement: A fixture file is written in one call

`Root::file(path, body)` SHALL create the parent directories of `path` under
the root, write `body`, and return the full path. `Root::read(path)` SHALL
return the file's text.

#### Scenario: A nested config file

- **WHEN** a test calls `root.file(".config/ver.toml", body)` on a fresh scenario
- **THEN** `.config/` exists under the scenario, the returned path is
  `<scenario>/.config/ver.toml`, and `root.read(".config/ver.toml")` equals `body`

### Requirement: Suites and scenarios own their temporary directories

`Suite::new(name)` SHALL create a temporary directory whose name starts with
`name`. `suite.scenario(name)` SHALL create a separate directory inside the
suite's. Each directory SHALL be removed when its owner drops.

#### Scenario: Two scenarios do not share files

- **WHEN** a test writes `Cargo.toml` in `suite.scenario("first")`
- **THEN** `suite.scenario("second")` has no `Cargo.toml`, and both
  directories sit inside the suite's directory

#### Scenario: A dropped scenario is gone

- **WHEN** a scenario holding `a.md` drops
- **THEN** `a.md` no longer exists and the suite's directory still does

#### Scenario: A scenario cannot outlive its suite

- **WHEN** a test drops a `Suite` and then writes through one of its scenarios
- **THEN** the test does not compile (E0505), because the scenario borrows
  the suite

### Requirement: A fixture never writes outside its root

`Root::file` and `Root::read` SHALL panic, writing nothing, when the path is
absolute or contains `..`.

#### Scenario: A climbing path

- **WHEN** a test calls `root.file("../outside.md", "x")`
- **THEN** the call panics and no `outside.md` is written next to the root

### Requirement: CLI subprocess environment scrubbing and plain-JSON checks

`ctl-fixture` SHALL expose `cli_command` and `scrub_env` to remove ambient colour (`CLICOLOR`, `CLICOLOR_FORCE`, `FORCE_COLOR`, `NO_COLOR`, `COLORTERM`), `COLUMNS`, `GITHUB_ACTIONS`, and `CTL_CORE_*` variables from spawned commands while keeping `tempfile` as its sole dependency.
It SHALL also expose `assert_no_ansi_bytes` and `run_json_under_forced_color` to assert that JSON subprocess output emits zero ANSI escape (`0x1b`) bytes under `CLICOLOR_FORCE=1`.

#### Scenario: Ambient variables are removed before child execution

- **WHEN** a test builds a subprocess with `cli_command` while colour, `COLUMNS`, `GITHUB_ACTIONS`, and `CTL_CORE_*` variables are set in the parent environment
- **THEN** the child sees none of those variables while unrelated environment variables remain intact

#### Scenario: Forced colour reveals ANSI leaks in JSON output

- **WHEN** a test runs a JSON CLI invocation through `run_json_under_forced_color`
- **THEN** the child runs with `CLICOLOR_FORCE=1`, `FORCE_COLOR=3`, and `COLORTERM=truecolor`, and the helper fails if stdout or stderr contains `0x1b`
