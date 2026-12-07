# Design

## Context

The input document turns each key into argument tokens that Clap parses with the command line ([input-document][input-document]).
`usable` and `named` in `app/document.rs` decide which arguments are keys, and `encode` decides what each key takes by the argument's action.

## Decisions

### 1. One rule for keys

`input_schema` lists the keys by the rule reading a document applies, so a key the schema names is a key the document accepts, and no other:

1. `usable` accepts the argument.
   Hidden arguments, help, version, `--input`, `--input-format`, ctl-core's output flags and the format registry's shorthands, such as `--json`, are out.
2. `named` finds it: an option or flag is keyed by its long name, such as `dry-run`, never its Clap id `dry_run`, and a positional by its id.
   An argument with only a short name is out.
3. `encode` accepts its action: `SetTrue`, `Count`, `Set` or `Append`; a `SetFalse` flag is out.
4. A positional is out when the command has a last or skippable positional, since `positional_refusal` refuses it from a document.

`input_schema` calls the reader's own `usable` and `named`, so the two cannot drift; the scenarios guard the action and positional rules.

The command's own arguments and the globals visible at its level count.
Each property also records how the command line sets it: `x-ctl-flag` with the flag, such as `--dry-run`, or `x-ctl-positional` with its rank.
The rank is 0-based among the positionals, Clap's index minus 1, as the reader ranks them.
A caller can then show the same argument both ways.

Alternative: derive it from `surface::Surface`.
It lost: `SurfaceArgument` keeps no action, value parser or choices, and `surface-model` is another feature to turn on.

### 2. Types follow `encode`

| Argument | Schema |
|:--|:--|
| A flag that sets true | `boolean` |
| A counted flag | `integer`, `minimum` 0, `maximum` 255 |
| An option or positional with one value | the value's schema |
| One that appends or takes several values | `array` of the value's schema |

A value's schema is `string` with `enum` when the argument has possible values.
Otherwise the value parser's type decides: `bool` is `boolean`, and `f32` and `f64` are `number`.

An integer type is `integer`, with `minimum` and `maximum` from its range up to 32 bits, such as 0 and 255 for `u8`.
A 64-bit type, `usize` and `isize` keep only `minimum` 0 when unsigned, so the schema is the same on every target.

A ranged value parser, such as `value_parser!(i64).range(1..=10)`, keeps its type's range, since Clap does not expose the bounds; Clap still refuses a value outside them.

Any other type is `string`.
A value parser of the CLI's own, such as one that accepts only a UUID, is `string`.
Its rule stays in Clap, which refuses a bad value with its own message.

Alternative: ask each CLI for a schema per argument.
It lost: the CLI would declare each argument twice.

### 3. Prose and defaults

`description` is the argument's help, the long help when it has one.
`default` is the default value when the argument has exactly one, as its schema's type reads it.

### 4. The result

`App::input_schema(&self, path: &[&str]) -> Option<serde_json::Value>` is a method, so it sees the format registry's shorthands as the reader does.
It builds the command the parse reads before walking to `path`, so globals reach each level as the parse sees them.
It returns `None` when `path` names no subcommand, including Clap's generated `help` subcommand.

`build()` runs Clap's debug assertions, so a malformed command panics in a debug build, as the parse does.
The schema is an object with `type` `object`, `properties`, `required` listing the arguments Clap requires, and `additionalProperties` `false`.
It is plain data: a CLI writes it into a file, a Rex action or an MCP tool as it needs.

Alternative: a `--input-schema` flag on every command.
It lost for now: no consumer asked for it, and it would add a flag to every help page.

## Risks

1. Clap's rules across arguments become two markers, which JSON Schema does not enforce; Clap still refuses a document that breaks them.
   - `x-ctl-conflicts` lists `conflicts_with` and exclusive groups as key pairs, and pairs each `exclusive(true)` argument with every other key at its level.
   - `x-ctl-one-of` lists each required group as a key set, meaning at least one of its keys is present; exclusivity comes only from `x-ctl-conflicts`.
   - A group that allows several members adds no conflict, and still adds its set when it is required.
2. Clap's conditional rules are not represented, and Clap refuses a document that breaks them: `requires`, `requires_if` and `requires_ifs`, the `required_if_*` family, and the `required_unless_present*` family.
3. `default_value_if` and `default_value_ifs` change a default by another argument's value, so a property's `default` is only the unconditional one.
4. `overrides_with` is not represented, and Clap does not refuse it: given both keys, the parse keeps the last and drops the other without an error.
   A caller sends only one of them.

[input-document]: ../2026-12-06-input-document/design.md
