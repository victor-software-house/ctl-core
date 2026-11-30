# Proposal

## Motivation

[CTC-070][ledger] asks for the shape of a command's input document as data.
ctl-core's input document fills a command from a mapping whose keys are the command's long names and positional ids, and Clap checks each value.
Nothing tells a caller which keys exist, which are required, or what each one takes, short of reading `--help` text.

rawr renders Rex actions from its commands, so `rex do rawr_resume session=<id>` takes what `rawr resume` takes.
Its renderer repeats ctl-core's key rules and knows only three types, with no descriptions or choices.
`rex actions --json` shows each action's schema to agents and scripts, so that schema is the contract they read (operator, 2026-11-30).

## Changes

1. With `input-document`, `ctl_core::input_schema` returns the JSON Schema of the input document of one command, chosen by its path below the root.
2. The schema's properties are exactly the keys the document accepts, by the same rule that reads a document.
3. Each property carries the type the argument's action and value parser give, its choices, its help as `description`, and its default.
4. Arguments Clap requires are `required`, and no other key is allowed.

## Capabilities

### New Capabilities

- `input-schema`: the JSON Schema of a command's input document.

### Modified Capabilities

None.

## Impact

1. Modules: new `ctl-core/src/app/document/schema.rs`, the key rule in `ctl-core/src/app/document.rs` shared with it, and the re-export in `ctl-core/src/lib.rs`.
2. A patch release, as the API only grows; rawr takes it to render its Rex actions.

[ledger]: ../../../tasks.yaml
