# Proposal

## Motivation

`Hook::new(bin, subcommand, variable)` in [`shell_init.rs`][shell-init] accepts one subcommand word and one non-empty variable check.
A CLI whose hook passes a flag such as `rawr --startup` cannot use `Hook::new` because it rejects words starting with `-`.

A terminal multiplexer hook also needs more than one guard.
A GUI app launched from a Rex pane inherits `REX_BLOCK` into its integrated terminal, where `TERM_PROGRAM` is not `rex` and `TERMINAL_EMULATOR` is set.
Without multiple guards in `Hook`, consumers either spawn the binary in unrelated terminals or duplicate shell syntax outside ctl-core.

This change delivers shell-init flags and environment guards ([CTC-074][ledger]).

## Changes

1. Add `Hook::command(bin, args)` and `Hook::arg(arg)` so a hook can pass flags and subcommand arguments that require no shell quoting.
2. Add `Hook::require_set(variable)`, `Hook::require_equals(variable, expected)`, and `Hook::require_unset(variable)` to compose environment guards in declaration order.
3. Add `HookError::Arg` and `HookError::Expected` to the `#[non_exhaustive]` error enum.
4. Keep `Hook::new(bin, subcommand, variable)` and its rendered scripts byte-identical for existing callers.
5. Add snapshot, shell syntax, `shellcheck --enable=all`, and pseudo-terminal behaviour tests for guarded multi-argument hooks across bash, zsh, and fish.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `shell-init`: `Hook` supports arbitrary plain command arguments (including flags) and composable `set`, `equals`, and `unset` environment guards.

## Impact

1. Code: [`crates/core/src/shell_init.rs`][shell-init] and [`crates/core/tests/shell_init.rs`][shell-init-tests].
2. Docs: [`crates/core/AGENTS.md`][crate-agents] and rustdoc on [`shell_init`][shell-init].
3. Size: `shell-init` is an optional feature outside the `check:size` tiers, so tier budgets do not move.
4. Release: a `ctl-core: patch` changeset in the 0.8.0 candidates.

[ledger]: ../../../../tasks.yaml
[shell-init]: ../../../../crates/core/src/shell_init.rs
[shell-init-tests]: ../../../../crates/core/tests/it/shell_init.rs
[crate-agents]: ../../../../crates/core/AGENTS.md
