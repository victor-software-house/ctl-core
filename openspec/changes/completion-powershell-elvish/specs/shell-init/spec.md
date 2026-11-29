## MODIFIED Requirements

### Requirement: The verb prints the hook script for one shell

`InitCommand`, flattened into a CLI's subcommands, SHALL parse `<bin> init <SHELL>` for `bash`, `zsh`, and `fish` only, as an `InitShell`, and `InitCommand::script(hook)` SHALL return `hook.script(shell)`.
The `Script` it returns SHALL name the matching `Shell`.
Any other value, including `powershell`, `pwsh`, and `elvish`, SHALL fail with Clap's invalid-value error.

#### Scenario: fish

- **WHEN** `toy-cli init fish` is parsed and its command's script is taken for the toy hook
- **THEN** it equals `hook.script(InitShell::Fish)`, and its `shell` is `Shell::Fish`

#### Scenario: A shell with no hook

- **WHEN** the command line passes `init pwsh`
- **THEN** the parse fails with `ErrorKind::InvalidValue`
