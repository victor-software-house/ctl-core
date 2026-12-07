## MODIFIED Requirements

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

### Requirement: An unsupported shell is an error

When `COMPLETE` names an unsupported shell, the hook SHALL report the error on stderr, naming bash, zsh, fish, powershell, and elvish, and exit non-zero.

#### Scenario: An unsupported shell

- **WHEN** `COMPLETE=nu` is set and `toy` runs with no arguments
- **THEN** stderr names bash, zsh, fish, powershell, and elvish, and the exit code is not 0

## ADDED Requirements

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
