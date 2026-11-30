## ADDED Requirements

### Requirement: The schema names exactly the document's keys

With `input-document`, `App::input_schema` SHALL return a JSON Schema object for the command at the given path, with `additionalProperties` set to `false`.
Its properties SHALL be the keys that command's input document accepts and no others.
It SHALL return `None` for a path that names no subcommand.

#### Scenario: A command's keys

- **WHEN** `toy add` declares `--title <TITLE>` required, `--priority <N>` as `u8`, a hidden `--debug`, and the positional `file`, and a test calls `app.input_schema(&["add"])`
- **THEN** the properties are `title`, `priority` and `file`, `required` is `["title"]`, and `debug`, `help`, `input`, `input-format` and `format` are absent
- **AND** `title` records `x-ctl-flag` `--title`, and `file` records `x-ctl-positional` 0

#### Scenario: An exclusive argument

- **WHEN** `toy add` also declares `--list` with `exclusive(true)`
- **THEN** `x-ctl-conflicts` pairs `list` with every other key of `add`

#### Scenario: Arguments a document cannot fill

- **WHEN** `toy add` also declares a short-only `-q`, a `SetFalse` flag `--no-cache`, and the root declares a global `--trace`
- **THEN** `q` and `no-cache` are absent, and `trace` is present at `add` and at the nested `remote add`

#### Scenario: An unknown path

- **WHEN** the test calls `app.input_schema(&["nope"])`
- **THEN** it returns `None`

### Requirement: Each key carries its type, choices, help and default

Each property SHALL carry the type its argument's action and value parser give, `enum` for possible values, the help as `description`, and a single default as `default`.

#### Scenario: Types

- **WHEN** `toy add` declares `--dry-run` as a flag, `-v`/`--verbose` counted, `--priority <N>` as `u8`, `--tag <TAG>` appending, and `--color <WHEN>` with possible values `auto`, `always` and `never` and default `auto`
- **THEN** `dry-run` is `boolean`, `verbose` is `integer` from 0 to 255, `priority` is `integer` from 0 to 255, `tag` is an `array` of `string`, and `color` is `string` with that `enum` and `default` `auto`

#### Scenario: A value parser of the CLI's own

- **WHEN** `--session <ID>` uses a function that accepts only a UUID, with help "The session to resume"
- **THEN** `session` is `string` with `description` "The session to resume"
