# Design

## Context

The input document turns each key into argument tokens that Clap parses with the command line ([input-document][input-document]).
`usable` and `named` in `app/document.rs` decide which arguments are keys, and `encode` decides what each key takes by the argument's action.

## Decisions

### 1. One rule for keys

`input_schema` lists the keys through the same `usable` filter that reading a document uses, so a key the schema names is a key the document accepts, and no other.
The command's own arguments and the globals visible at its level count; hidden arguments, help, version, `--input`, `--input-format` and ctl-core's output flags do not.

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
Otherwise the value parser's type decides: `bool` is `boolean`, a signed or unsigned integer type is `integer`, with `minimum` 0 when unsigned, `f32` and `f64` are `number`, and any other type is `string`.
A value parser of the CLI's own, such as one that accepts only a UUID, is `string`: its rule stays in Clap, which refuses a bad value with its own message.

Alternative: ask each CLI for a schema per argument.
It lost: the CLI would declare each argument twice.

### 3. Prose and defaults

`description` is the argument's help, the long help when it has one.
`default` is the default value when the argument has exactly one, as its schema's type reads it.

### 4. The result

`input_schema(command: &Command, path: &[&str]) -> Option<serde_json::Value>` returns `None` when `path` names no subcommand.
The schema is an object with `type` `object`, `properties`, `required` listing the arguments Clap requires, and `additionalProperties` `false`.
It is plain data: a CLI writes it into a file, a Rex action or an MCP tool as it needs.

Alternative: a `--input-schema` flag on every command.
It lost for now: no consumer asked for it, and it would add a flag to every help page.

## Risks

1. A rule that Clap holds beyond one argument, such as `conflicts_with` or a group, is not in the schema; Clap still refuses a document that breaks it.

[input-document]: ../input-document/design.md
