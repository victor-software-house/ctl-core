# presentation Specification

## Purpose

How ctl-core lays out records, lists, JSON, and width, and which of those an owner or an operator can change.

## Requirements

### Requirement: Record style is a public option

ctl-core SHALL render a `Fields` record in the record style set on
`RenderOptions`, and SHALL use `KeysRight` when none is set.

#### Scenario: Borderless record

- **WHEN** a consumer renders a two-field record with the `KeysRight` record style at width 80
- **THEN** the output contains no box-drawing characters
- **AND** each key is right-aligned in one column

#### Scenario: Consumer keeps the box

- **WHEN** a consumer sets the `Boxed` record style
- **THEN** the record renders inside a full frame

### Requirement: List style is a public option

ctl-core SHALL render a `Table` list in the frame set on `RenderOptions`
(`frame`), and SHALL use `Frame::Grid` when none is set.

#### Scenario: Header rule

- **WHEN** a consumer renders a three-row list with the `HeaderRule` frame
- **THEN** exactly one horizontal rule appears, directly under the header
- **AND** no vertical rule appears

### Requirement: Row separation is a public option

ctl-core SHALL separate rows only when row separation is set, and SHALL
default to no separation.

#### Scenario: Rule between rows

- **WHEN** a consumer renders a three-row list with row separation `Rule`
- **THEN** a horizontal rule appears between each pair of rows

#### Scenario: Default

- **WHEN** row separation is not set
- **THEN** rows print on consecutive lines with no rule and no blank line

### Requirement: JSON layout is a public option and never carries ANSI

The `json` format SHALL print a whole document in the layout set on `View`, and SHALL use `Pretty` when none is set.
Under `--stream` it SHALL write each record compact on one line, whatever the layout.
It SHALL never write an escape sequence into JSON output.

#### Scenario: Pretty JSON

- **WHEN** a consumer prints a model with `--format json` and the `Pretty` layout
- **THEN** the output is valid JSON indented by two spaces

#### Scenario: Forced colour

- **WHEN** a consumer prints JSON with `--color always` and `CLICOLOR_FORCE=1`
- **THEN** the output contains no `ESC` byte

#### Scenario: A stream ignores the layout

- **WHEN** a consumer sets the `Pretty` layout and runs a command with `--stream --json`
- **THEN** each record is on one line

### Requirement: Identifiers have their own role

ctl-core SHALL render text marked as an identifier bold in the terminal's
foreground colour.
It SHALL keep the token style for flags and commands.

#### Scenario: Id column

- **WHEN** a consumer renders a list whose id column is set, with colour on
- **THEN** each id is wrapped in the bold escape and no colour escape
- **AND** a token in the same document keeps its token colour

### Requirement: Automatic width keeps a two-column buffer

ctl-core SHALL subtract 2 columns from an automatically detected width by
default, and SHALL keep an explicit width exact. The detected width SHALL come
from the stream being written, stdout for a result and stderr for help printed
after a usage error.

#### Scenario: Detected width

- **WHEN** stdout is not a terminal and `COLUMNS=119`
- **THEN** no rendered line is wider than 117 columns

#### Scenario: Explicit width

- **WHEN** a consumer sets an explicit width of 100
- **THEN** the renderer lays out to 100 columns with no buffer

#### Scenario: Help on a narrow stderr

- **WHEN** stdout is a pipe, stderr is a terminal 50 columns wide, and a usage error prints help to stderr
- **THEN** no line of the help is wider than 48 columns

### Requirement: Undetected width uses a fallback width

ctl-core SHALL lay out `pretty` output to the fallback width when neither the stream being written nor `COLUMNS` gives a width.
It SHALL let a consumer change or disable the fallback width.
The fallback SHALL NOT change the minimum applied to a detected width.

#### Scenario: Everything piped

- **WHEN** stdout is a pipe, `COLUMNS` is unset, and the format is `pretty`
- **THEN** no rendered line of a schema-4 `qctl show` is wider than 80 columns

#### Scenario: Fallback disabled

- **WHEN** a consumer sets the fallback width to `None` and no width is detected
- **THEN** the table renders at its natural width

### Requirement: The environment picks a style the owner left open

ctl-core SHALL read each style option from its environment variable when the
library owner has not set that option.
It SHALL ignore the variable when the owner has.

#### Scenario: Boxed record from the shell

- **WHEN** `CTL_CORE_RECORD_STYLE=boxed` is set and the consumer sets no record style
- **THEN** records render inside a full frame

#### Scenario: The owner's choice wins

- **WHEN** `CTL_CORE_JSON_LAYOUT=compact` is set and the consumer sets `JsonLayout::Pretty`
- **THEN** JSON output is indented by two spaces

### Requirement: Each variable name can be replaced or disabled

ctl-core SHALL let a consumer replace the ordered names read for each style
option, and SHALL read no variable when the list is empty.

#### Scenario: Disabled lookup

- **WHEN** a consumer sets `record_style_envs(&[])` and `CTL_CORE_RECORD_STYLE=boxed` is set
- **THEN** records render with keys right-aligned and no frame

### Requirement: An unaccepted value is named

ctl-core SHALL ignore a style variable whose value is not accepted, and `App`
SHALL print one warning line to stderr that names the accepted values.

#### Scenario: A typo in the list style

- **WHEN** `CTL_CORE_LIST_STYLE=boxes` is set and a consumer runs through `App`
- **THEN** stderr contains `CTL_CORE_LIST_STYLE=boxes is ignored; use one of grid, header-rule, plain`
- **AND** lists render in the default grid

### Requirement: A notice separator takes the plain role's style

ctl-core SHALL draw the separators of a notice in the style the theme gives
`Role::Plain`, as it draws the plain text of a paragraph.

#### Scenario: A styled plain role

- **WHEN** a theme gives `Role::Plain` an underline and a document holds a warning notice, rendered with colour at width 60
- **THEN** the ` · ` after the label is written inside an underline sequence

### Requirement: The column floor is a public option

ctl-core SHALL take the column floor from `RenderOptions`, `View`, and `App`, then from `CTL_CORE_COLUMN_FLOOR`, then 8 cells.
A floor of 0 SHALL leave each column at the limit its overflow sets, header included.

#### Scenario: Floor from the environment

- **WHEN** `CTL_CORE_COLUMN_FLOOR=12` is set and a consumer sets no floor
- **THEN** no column with values wider than 12 cells renders narrower than 12 cells

#### Scenario: Floor off

- **WHEN** a consumer sets a floor of 0
- **THEN** an ellipsis column with a 5-cell header can narrow to 1 cell, as before this change

### Requirement: The table fit is a public option

ctl-core SHALL take the table fit from the table, then `RenderOptions`, `View`, and `App`, then `CTL_CORE_TABLE_FIT`, then `stack`.
Under `wrap`, a table that cannot fit at its floors SHALL keep its grid at its floors and run past the width, framed or not.

#### Scenario: Wrap from the environment

- **WHEN** `CTL_CORE_TABLE_FIT=wrap` is set and a six-column list with 8-cell floors renders at width 40
- **THEN** the grid is drawn, with every column at its floor

#### Scenario: A framed grid under wrap

- **WHEN** `CTL_CORE_TABLE_FIT=wrap` is set and a framed six-column grid with 8-cell floors renders at width 40
- **THEN** the framed grid is drawn with every column at its floor, wider than 40 cells, and its frame aligned

#### Scenario: An unaccepted value

- **WHEN** `CTL_CORE_TABLE_FIT=fold` is set
- **THEN** the run prints a warning that names the variable and the accepted values `stack` and `wrap`

### Requirement: A JSON error keeps a field per part

The JSON error envelope SHALL carry each part of a failure in its own field: `message` as one sentence, `causes`, `problems`, `usage` and `parse`, each left out when empty.
No field SHALL carry a part that has a field of its own, and no field SHALL contain ANSI.

#### Scenario: An unknown argument

- **WHEN** a CLI built with `app` runs `toy show --bogus --format json`
- **THEN** stderr is one envelope whose `message` is one sentence, whose `parse.reason` is `unknown_argument`, and whose `usage` is `toy show [OPTIONS] <ID>`

#### Scenario: The parts clap's error-context gives

- **WHEN** the same CLI is built with ctl-core's `error-context` feature and runs the same command
- **THEN** `parse.argument` is `--bogus` and `parse.tips` holds clap's tip, and `message` holds neither

#### Scenario: Missing arguments

- **WHEN** a CLI built with ctl-core's `error-context` runs `toy copy a` and `copy` needs `<FROM>` and `<TO>`
- **THEN** `parse.missing` is `["<TO>"]`, and pretty prints clap's list as it did before

#### Scenario: A refused input

- **WHEN** an input with two problems is refused under `--format json`
- **THEN** `problems` holds two objects, each with its `input`, `line`, `column`, `field` and `message`, and `message` names the input and the two problems

#### Scenario: A handler error with causes

- **WHEN** a handler returns an error `reading config` caused by `no such file`
- **THEN** `message` is `reading config` and `causes` is `["no such file"]`

### Requirement: Pretty errors read as before

The `pretty` error SHALL print the text a person reads, kept beside the parts, so its output is byte-identical to what it printed before this change, in a build with ctl-core's `error-context` and in one without.

#### Scenario: A handler error in pretty

- **WHEN** the same handler error is written by `pretty`
- **THEN** stderr reads `toy: reading config: no such file`, as it does today

### Requirement: A document span can carry a link

`document::Text::link` SHALL add a span that points to a `Link`, and `file_link` SHALL build the link from an absolute path.
Only the pretty output SHALL write the link, and only as the terminal-output spec allows.
`Document::render` SHALL write links under `ColorMode::Always` and none under any other mode.
JSON, TSV, CSV, and Markdown SHALL print the text and never the link.

#### Scenario: Colour forced

- **WHEN** a paragraph holds the text see, then a linked `the notes`, and renders with `ColorMode::Always`
- **THEN** `the notes` sits between the open and close sequences

#### Scenario: Colour off

- **WHEN** the same paragraph renders with `ColorMode::Never`
- **THEN** the output is `see the notes` and holds no ESC byte

#### Scenario: A wrapped link

- **WHEN** a linked paragraph wraps at width 16 with `ColorMode::Always`
- **THEN** each line is opened and closed, and the text without the sequences equals the `Never` output

#### Scenario: JSON

- **WHEN** a model with a linked cell is written as JSON
- **THEN** the output holds the value and no link

#### Scenario: A relative file path

- **WHEN** `file_link` takes `my report.txt`
- **THEN** it returns a relative-path error

### Requirement: Non-TTY stderr errors stay unwrapped

`Format::write_error` SHALL wrap error lines to width when stderr is attached to a terminal or when an explicit width is configured, and SHALL render unwrapped lines when stderr is piped or redirected without an explicit width.

#### Scenario: Piped stderr error

- **WHEN** stderr is a pipe, no explicit width is configured, and a handler returns an error longer than 80 columns
- **THEN** stderr writes the entire error on one line with no soft line breaks

#### Scenario: Explicit width error

- **WHEN** a CLI configures an explicit width of 40 and a handler returns an error longer than 80 columns
- **THEN** stderr wraps the error within 40 columns

### Requirement: A command handle prints plain on piped stdout

A `Present` result MAY provide a bare handle through `Present::handle`.
When stdout is not a terminal and `View` uses a defaulted format rather than an explicitly named format, `View` SHALL write only that sanitized handle on one plain line with no escape sequences, regardless of `CLICOLOR_FORCE`, `FORCE_COLOR`, or `--color`.

#### Scenario: Piped handle under forced colour

- **WHEN** stdout is a pipe, `CLICOLOR_FORCE=1`, `FORCE_COLOR=3`, and `--color always` are set, no `--format` or `--json` flag is passed, and the result returns `Some("box-abc123")` from `Present::handle`
- **THEN** stdout is `box-abc123` followed by a newline and contains no `ESC` byte

#### Scenario: Explicit format on a handle result

- **WHEN** stdout is a pipe and `--json` is passed for the same result
- **THEN** stdout contains the full JSON payload rather than the bare handle

### Requirement: Missing required arguments carry structured and pretty suggestions

A CLI MAY register suggesters via `App::suggest_missing` or
`App::suggest_missing_for`. On `MissingRequiredArgument`, non-empty results
SHALL populate `ParseFailure::suggestions` in ANSI-free JSON, append a `try:`
block to pretty stderr, and keep exit code 2; empty results SHALL leave the
error unchanged.

#### Scenario: Custom path suggester in pretty and JSON modes

- **WHEN** a CLI registers `App::suggest_missing(["deploy"], "env", ...)` and runs `toy deploy` with or without `--format json`
- **THEN** pretty stderr includes a `try:` block naming `toy deploy --env staging`, JSON stderr includes `error.parse.suggestions` with zero ESC bytes, and the command exits 2

#### Scenario: Empty suggester leaves error unchanged

- **WHEN** a registered suggester returns an empty list
- **THEN** `error.parse.suggestions` is omitted from JSON and no `try:` block appears in pretty stderr

### Requirement: Table width balance, column shares, and wrapped cell line caps are configurable

`RenderOptions` SHALL expose `table_balance` (`CTL_CORE_TABLE_BALANCE`),
`column_shares` (`CTL_CORE_COLUMN_SHARES`), and `max_cell_lines`
(`CTL_CORE_MAX_CELL_LINES`), and `document::Table` SHALL expose per-table
`column_share` and `max_cell_lines` overrides that take precedence over
`RenderOptions`. Wrapping without a line cap SHALL remain the default, and
`CTL_CORE_MAX_CELL_LINES=0` or `max_cell_lines(None)` SHALL disable the cap.

#### Scenario: Per-table overrides beat render options and environment

- **WHEN** a table sets `column_share` or `max_cell_lines(None)` while `RenderOptions` or `CTL_CORE_*` environment variables set different values
- **THEN** the table's settings take precedence for that table

#### Scenario: Invalid table layout environment values warn and fall back

- **WHEN** `CTL_CORE_TABLE_BALANCE`, `CTL_CORE_COLUMN_SHARES`, or `CTL_CORE_MAX_CELL_LINES` holds an invalid value
- **THEN** the variable is ignored, a warning names the variable and accepted format, and the default applies

### Requirement: Dedicated agent help footer on long help

`ctl-core` SHALL render `AgentHelp` as its own dedicated section (default heading `Agent`) after `Examples` rather than inside `Examples`.
By default it SHALL appear on root `--help` (`AgentHelpPlacement::LongOnly`) when configured via `App::agent_help` or automatically when built-in `skill` is active, keeping `-h` compact, and `App::without_agent_help` SHALL disable it.

#### Scenario: Long help renders Agent section apart from Examples

- **WHEN** a CLI sets `after_help` examples and enables built-in `skill` or `App::agent_help`
- **THEN** `--help` renders separate `Examples` and `Agent` sections while `-h` omits the `Agent` section by default

### Requirement: Global did-you-mean suggestions on parse and built-in errors

Without enabling `clap/suggestions`, `App` SHALL suggest close visible subcommands (including active built-in verbs `describe`, `skill`, `man`, and `mcp`), long flags, and enumerated values on `InvalidSubcommand`, `UnknownArgument`, and `InvalidValue` errors in both pretty stderr and `ParseFailure` JSON fields, unless disabled via `App::without_suggestions` or already populated by Clap.
Built-in `describe` and `man` unknown-command errors SHALL include close command suggestions as well.

#### Scenario: Typo on subcommand or built-in verb suggests close match

- **WHEN** a CLI with `status` and built-in `skill` runs `<cli> skil` or `<cli> statuz --format json`
- **THEN** pretty stderr suggests `skill`, JSON stderr populates `error.parse.suggested_subcommands` with `["status"]`, and both exit 2

#### Scenario: Typo on flag suggests close flag without false positives

- **WHEN** a CLI runs `<cli> show --formaz json` versus `<cli> show --bogus`
- **THEN** `--formaz` suggests `--format` while `--bogus` emits no suggestion
