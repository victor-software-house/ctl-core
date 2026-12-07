# Complete the completion verb with PowerShell and elvish

## Motivation

`completion <SHELL>` takes bash, zsh, and fish.
The dynamic engine ctl-core already uses, [`clap_complete::env`][env], has completers for five shells: bash, elvish, fish, PowerShell, and zsh.
Two of them have no value in ctl-core, so a CLI cannot print their registration, and `COMPLETE=elvish toy` fails with an unknown-shell error.

mise serves a completion in zsh, bash, fish, and PowerShell, and runs `<bin> completion <shell>` with its own name for the shell, so PowerShell must also answer to `pwsh`.

[CTC-068][ledger] ships the two shells that have a reference implementation in `clap_complete`.
Nushell and xonsh have no dynamic completer there, and writing one is out of scope.
Nushell, run-time usage entries, and forkctl's own copy stay with [CTC-051][ledger].

## Changes

1. `Shell` gains `PowerShell`, with the value `powershell` and the alias `pwsh`, and `Elvish`.
   Their JSON names are `powershell` and `elvish`, and the enum stays exhaustive.
2. `Shell::script`, `completion <SHELL>`, and `COMPLETE=<shell>` print their registrations.
   `COMPLETE=pwsh` reads the same alias.
3. `init <SHELL>` keeps bash, zsh, and fish, because its hook has no reference implementation for the two new shells.
   `InitArgs` takes a new closed type, `InitShell`, which converts into `Shell` for the `Script` it returns.
   `Hook::script` takes an `InitShell`.
   `init pwsh` still fails with Clap's invalid-value error.
4. Each new script is a snapshot and passes a real shell's syntax check.
   `mise.test.toml` pins PowerShell and elvish, and fails a test when one is missing.
5. The docs name the set and the startup line of each new shell.

**BREAKING.**
A match on `Shell` needs two more arms.
`InitArgs::shell` and `Hook::script` take an `InitShell`.
The change ships as `patch!` in the 0.8.0 candidate train.

## Capabilities

- Modified: `completion`, `shell-init`, `snapshot-tests`, `public-api`.

## Impact

- `ctl-core/src/shell.rs`, `completion.rs`, and `shell_init.rs`.
- The tests `completion.rs` and `shell_init.rs`, `tests/support/shells.rs`, three snapshots, and `mise.test.toml` with its lock.
- `README.md`, `ctl-core/AGENTS.md`, `ctl-core/Cargo.toml`, and `docs/research/shell-completion.md`.
- Consumers that match `Shell` or call `Hook::script`.

[env]: https://docs.rs/clap_complete/4.6.11/clap_complete/env/index.html
[ledger]: ../../../../tasks.yaml
