# completion Specification

## Purpose

The `completion <SHELL>` verb every ctl CLI gets from ctl-core, the dynamic registration script it prints, and the `COMPLETE` environment hook that answers the shell.

## Requirements

### Requirement: A shell is a Clap value

`ctl_core::shell::Shell` SHALL parse from the Clap values `bash`, `zsh`, `fish`, `powershell`, and `elvish`.
It SHALL also parse `pwsh` as `powershell`, and SHALL reject any other value with Clap's invalid-value error.

#### Scenario: A known shell

- **WHEN** a CLI's argument has type `Shell` and the command line passes `zsh`
- **THEN** the argument parses as `Shell::Zsh`

#### Scenario: PowerShell by either name

- **WHEN** the command line passes `powershell` or `pwsh`
- **THEN** the argument parses as `Shell::PowerShell` both times

#### Scenario: Elvish

- **WHEN** the command line passes `elvish`
- **THEN** the argument parses as `Shell::Elvish`

#### Scenario: An unknown shell

- **WHEN** the command line passes `nu`
- **THEN** the parse fails with `ErrorKind::InvalidValue`

### Requirement: Every ctl CLI has the same completion verb

A CLI that flattens `CompletionCommand` into its subcommands SHALL accept `<bin> completion <SHELL>`.
The help of that verb SHALL read "Print the script that loads shell completion for this command".
That help SHALL name bash, zsh, fish, powershell, and elvish in the argument's value list and help.

#### Scenario: The verb parses

- **WHEN** a toy CLI named `toy` flattens `CompletionCommand` and runs `toy completion fish`
- **THEN** it parses as `CompletionCommand::Completion` with shell `Shell::Fish`

#### Scenario: The verb's help

- **WHEN** ctl-core renders help for `toy completion`
- **THEN** the help holds the about line, the value list `[bash|zsh|fish|powershell|elvish]`, and "bash, zsh, fish, powershell, or elvish"

### Requirement: The script is the dynamic registration

`Shell::script(bin)` SHALL return `clap_complete`'s dynamic registration for
that shell, with the variable `COMPLETE`, the registered command `bin`, and
the completer `bin` called by name.

#### Scenario: fish

- **WHEN** `Shell::Fish.script("toy")` runs
- **THEN** its text is the line `complete --keep-order --exclusive --command toy --arguments "(COMPLETE=fish toy -- (commandline --current-process --tokenize --cut-at-cursor) (commandline --current-token))"`

#### Scenario: bash

- **WHEN** `Shell::Bash.script("toy")` runs
- **THEN** its text sets `COMPLETE="bash"`, calls `"toy" -- "${words[@]}"`, and registers with `complete -o nospace -o bashdefault -o nosort -F _clap_complete_toy toy`

### Requirement: The zsh script completes on the first TAB from fpath

The zsh script SHALL start with `#compdef <bin>`.
It SHALL end with lines that run the completer when zsh autoloads the file as
the function `_<bin>`.
Those lines SHALL do nothing when the file is sourced.

#### Scenario: The appended lines

- **WHEN** `Shell::Zsh.script("demo-cli")` runs
- **THEN** its text starts with `#compdef demo-cli` and ends with the three lines `if [[ ${funcstack[1]} == _demo-cli ]]; then`, `_clap_dynamic_completer_demo_cli "$@"` indented four spaces, and `fi`

### Requirement: The script survives quiet and colour settings

`shell::view(format)` SHALL print a `Script` in `format`, with no colour, whatever quiet setting the CLI's own view would apply.
Every format other than `json`, built-in or registered, SHALL print the script text unchanged, ending in exactly one newline.
JSON output SHALL be an object with the shell's name under `shell` and the script under `text`.

#### Scenario: Pretty output

- **WHEN** the `Script` for `Shell::Zsh` and `toy` is captured through `shell::view` with `pretty`
- **THEN** the captured stdout is the script text with one trailing newline and no ESC byte

#### Scenario: Piped output

- **WHEN** `eval "$(toy completion zsh)"` runs, so stdout is a pipe and the format is `tsv`
- **THEN** the captured stdout is the same script text as in `pretty`

#### Scenario: CSV output

- **WHEN** `TOY_FORMAT=csv toy completion zsh` runs
- **THEN** the captured stdout is the same script text as in `pretty`

#### Scenario: JSON output

- **WHEN** the same script is captured through `shell::view` with `json`
- **THEN** stdout parses as JSON with `shell` equal to `"zsh"` and `text` equal to the script text

### Requirement: The environment prints the registration

`App::completion()` SHALL add a pre-parse hook. When `COMPLETE` names a
supported shell and no word follows a `--` in argv, the hook SHALL print the
same text as `Shell::script(bin)` and exit 0.

#### Scenario: A registration request

- **WHEN** `COMPLETE=zsh` is set and `toy` runs with no arguments
- **THEN** stdout holds `Shell::Zsh.script("toy")`'s text and the exit code is 0

### Requirement: The environment prints candidates

When `COMPLETE` names a supported shell and words follow `--`, the hook
SHALL print `clap_complete`'s candidates for those words and exit 0.

#### Scenario: A candidate request

- **WHEN** `COMPLETE=fish` is set and `toy -- toy st` runs
- **THEN** stdout holds `status`, a tab, and `Show status`, and the exit code is 0

### Requirement: An ordinary run is left alone

When `COMPLETE` is unset, empty, or `0`, the run SHALL continue to the parse.

#### Scenario: A disabled request

- **WHEN** `COMPLETE=0` is set and `toy status` runs
- **THEN** the CLI runs `status` as without the hook

### Requirement: An unsupported shell is an error

When `COMPLETE` names an unsupported shell, the hook SHALL report the error on stderr, naming bash, zsh, fish, powershell, and elvish, and exit non-zero.

#### Scenario: An unsupported shell

- **WHEN** `COMPLETE=nu` is set and `toy` runs with no arguments
- **THEN** stderr names bash, zsh, fish, powershell, and elvish, and the exit code is not 0

### Requirement: The PowerShell and elvish scripts are the dynamic registration

`Shell::PowerShell.script(bin)` and `Shell::Elvish.script(bin)` SHALL return `clap_complete`'s dynamic registration for that shell, with the variable `COMPLETE` and the completer `bin` called by name.
Neither script SHALL carry lines that ctl-core adds.

#### Scenario: PowerShell

- **WHEN** `Shell::PowerShell.script("toy")` runs
- **THEN** its text registers `Register-ArgumentCompleter -Native -CommandName toy` and calls `& toy -- $args` with `$env:COMPLETE` set to `powershell`

#### Scenario: Elvish

- **WHEN** `Shell::Elvish.script("toy")` runs
- **THEN** its text sets `edit:completion:arg-completer[toy]` and runs `env` with `COMPLETE="elvish"` and `toy -- $@words`

### Requirement: The environment names PowerShell as either name

When `COMPLETE` is `powershell` or `pwsh` and no word follows a `--` in argv, the hook SHALL print `Shell::PowerShell.script(bin)` and exit 0.

#### Scenario: A registration request from pwsh

- **WHEN** `COMPLETE=pwsh` is set and `toy` runs with no arguments
- **THEN** stdout holds `Shell::PowerShell.script("toy")`'s text and the exit code is 0

### Requirement: Missing shell on completion suggests the detected shell

When `completion` runs without `<SHELL>`, ctl-core SHALL detect the running
shell and login shell via `Shell::from_path`, `Shell::resolved_running`, and
`Shell::resolved_login`. Recognised shells SHALL attach suggestions to
`ParseFailure::suggestions` and a `try:` block to pretty stderr with exit
code 2; unrecognised shells SHALL leave the error unchanged.

#### Scenario: Known login shell

- **WHEN** `toy completion` runs without `<SHELL>` from a non-shell parent with `SHELL=/bin/zsh`
- **THEN** the error carries a suggestion for `toy completion zsh` labelled `login shell` and exits 2

#### Scenario: Nested shell differs from login shell

- **WHEN** `toy completion` runs without `<SHELL>` inside `bash` with `SHELL=/bin/zsh`
- **THEN** the error suggests `toy completion bash` (`running shell`) followed by `toy completion zsh` (`login shell`) and exits 2

#### Scenario: Unknown or unset shell

- **WHEN** `toy completion` runs without `<SHELL>` with `SHELL` unset or set to `/usr/bin/nu` and no supported shell parent
- **THEN** no suggestions appear in JSON or pretty stderr and the command exits 2
