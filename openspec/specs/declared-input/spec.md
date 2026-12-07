# declared-input Specification

## Purpose

How a ctl CLI reads a config file.
It has shared garde rules and one loader that parses YAML or TOML and validates it once.
Every problem is placed on its file and line.

## Requirements

### Requirement: Shared validators complain in the repository's words

The `validate` feature SHALL provide garde `custom` rules generic over the
context:

- a path that stays inside the repository;
- one file name;
- a list that needs at least one entry;
- a value that cannot be empty.

Each message SHALL say what a person changes.

#### Scenario: An empty list names what it needs

- **WHEN** a schema field uses `at_least_one("label")`
- **AND** the file has `labels: []`
- **THEN** the problem reads `must declare at least one label`

### Requirement: One entry point loads a file

`Input::load` SHALL read the text, parse its shape with the parser of the
input's format, and validate it once with garde. For YAML, the parser is
`serde-saphyr`, which SHALL accept only `true` and `false` as booleans and
SHALL refuse duplicate keys and merge keys. For TOML, the parser is the
`toml` crate, which refuses duplicate keys by the TOML specification.

#### Scenario: A duplicate key is refused with its line

- **WHEN** a YAML file has `flag: true` on line 1 and `flag: false` on line 2
- **THEN** loading fails with one problem on line 2

#### Scenario: A TOML duplicate key is refused with its line

- **WHEN** a TOML file has `flag = true` on line 1 and `flag = false` on
  line 2
- **THEN** loading fails with one problem on line 2, column 1

#### Scenario: A TOML duplicate key without garde

- **WHEN** a build with only `input-toml` parses the same TOML file
- **THEN** `Input::parse` fails with one problem on line 2, column 1

### Requirement: Every schema problem names its file and line

A validation failure SHALL report every problem garde finds.
Each problem SHALL carry:

- the input's name;
- the line and column of the field it names, or of its nearest written
  ancestor, placed from the parts of garde's path and never from its printed
  string;
- the field path, as garde prints it, for display only;
- the message.

#### Scenario: Two problems in one file

- **WHEN** `ver.yaml` has `name: ''` on line 1 and `labels: []` on line 2
- **THEN** the error lists `ver.yaml:1:7: name: cannot be empty ...` and
  `ver.yaml:2:9: labels: must declare at least one label`

#### Scenario: A problem under a key that holds dots

- **WHEN** a map keyed by glob has the key `docs/**/*.md` on line 2 and an empty `label` below it on line 3
- **THEN** the problem for `files.docs/**/*.md.label` is on line 3, not on the `files` line

### Requirement: Frontmatter keeps the file's line numbers

`Input::frontmatter` SHALL split a text that starts with a `---` line into
the YAML up to the next `---` line and the body after it. A problem in the
frontmatter SHALL carry the line number it has in the whole file.

#### Scenario: A changeset fragment with an empty package

- **WHEN** a fragment's second line is `package: ''`
- **THEN** the problem is reported on line 2

### Requirement: An alias error names where its value is defined

When a value reached through an alias fails to parse, the problem SHALL sit
on the alias.
Its message SHALL name where the failing value is defined, counted from the
file, with no other position in the text.

#### Scenario: A value copied by an alias in frontmatter

- **WHEN** a Markdown file's frontmatter defines `base: &b` on line 2 with
  `port: eighty` on line 3, and line 4 is `copy: *b`, read into a type where
  `copy.port` is a `u16`
- **THEN** the problem is on line 4, column 7, and reads
  `invalid u16 (defined at line 3, column 9)`

### Requirement: Input limits are overridable field by field in tiers

`Input::parse` SHALL take each limit from the highest tier that sets it:

1. the call (`Input::limits`);
2. the repository (`limits` in `.config/input.<ext>`, default `REPO_FILE = ".config/input.toml"`, via `use_repo_limits` under any format feature);
3. the process (`set_default_limits`);
4. the default (ctl-core's shared defaults and serde-saphyr's YAML-only defaults).

`Loosened` SHALL carry `file: String` naming the discovered path.

#### Scenario: The process default applies

- **WHEN** `set_default_limits` sets `max_depth: 4` and a text nests six deep
- **THEN** the parse fails naming `max_depth (4)`

#### Scenario: The repository beats the process

- **WHEN** `.config/input.toml` sets `limits.max_depth = 8` and `use_repo_limits(root)` ran
- **THEN** the six-deep text parses

#### Scenario: The call beats the repository

- **WHEN** the input also carries `limits(Limits { max_depth: Some(5), .. })`
- **THEN** the parse fails naming `max_depth (5)`

#### Scenario: An unset field falls through

- **WHEN** the process sets `max_nodes: 20` and the repository sets only `max_depth`
- **THEN** a 30-item sequence fails naming `max_nodes (20)`

#### Scenario: A repository file with an unknown field

- **WHEN** `.config/input.toml` sets `limits.max_dept = 8`
- **THEN** `use_repo_limits` fails naming the file and `max_dept`

#### Scenario: The tiers of a TOML-only build

- **WHEN** a build with only `input-toml` sets `max_depth: 4` as the process default, and the call sets `max_depth: 5`
- **THEN** a TOML text six deep fails naming `max_depth (5)`

#### Scenario: Repository limits load from JSONC and refuse conflicts

- **WHEN** `<root>/.config/input.jsonc` raises `max_total_replayed_events` to `2000000`
- **THEN** `use_repo_limits(root)` installs the limit and returns a `Loosened` entry whose `Display` begins with `.config/input.jsonc raises`

### Requirement: The limits cover the whole budget, and a loosened one is reported

With `input-yaml`, `Limits` SHALL expose every `Budget` field except
`enforce_alias_anchor_ratio`, which stays on. `max_reader_input_bytes` SHALL
also cap text already in memory.

`use_repo_limits` SHALL return each field the
repository sets looser than its default.
A shared field's default is ctl-core's, and a YAML-only field's is
serde-saphyr's.
It SHALL return each field with its value and the default, for the CLI to
print as a warning.

#### Scenario: The alias ratio cannot be turned off

- **WHEN** `.ctl/input.yaml` sets `limits: {enforce_alias_anchor_ratio: false}`
- **THEN** `use_repo_limits` fails naming `enforce_alias_anchor_ratio`

#### Scenario: A repository loosens a limit

- **WHEN** `.ctl/input.yaml` sets `max_depth: 128`, `max_nodes: 10`,
  `max_reader_input_bytes: 536870912`, and `alias_anchor_ratio_multiplier: 1000`
- **THEN** `use_repo_limits` returns `max_reader_input_bytes`, `max_depth`, and
  `alias_anchor_ratio_multiplier` with their values and defaults, not
  `max_nodes`, and the `max_depth` one
  reads `.ctl/input.yaml raises max_depth to 128, above the default 64`

### Requirement: A limit error shows how to raise the limit

A refusal caused by a limit SHALL name the file, the line when known, the limit's field and value, and `raise limits.<field> in .config/input.toml`.
A limit hit while reading `.config/input.<ext>` itself SHALL point at the tool's process default reading `.config/input.toml`.

#### Scenario: Depth

- **WHEN** `deep.yaml` nests six deep under `max_depth: 4`
- **THEN** the error reads `deep.yaml:<line>:<column>: exceeds max_depth (4); raise limits.max_depth in .config/input.toml`

#### Scenario: Text already in memory

- **WHEN** an 18-byte text is parsed under `max_reader_input_bytes: 10`
- **THEN** the one problem has no line and reads `is 18 bytes, which exceeds max_reader_input_bytes (10); raise limits.max_reader_input_bytes in .config/input.toml`

#### Scenario: A limit hit while reading the repository file

- **WHEN** the process sets `max_depth: 1` and `.config/input.toml` nests two deep
- **THEN** `use_repo_limits` fails with `raise max_depth in the tool's process default, which reads .config/input.<ext>`

#### Scenario: A limit in a TOML-only build

- **WHEN** a build with only `input-toml` parses `a = { b = { c = { d = { e = 1 } } } }` under `max_depth: 4`
- **THEN** the problem is on line 1, column 23, and reads `exceeds max_depth (4); raise limits.max_depth in .config/input.toml`

### Requirement: The format is chosen, never guessed

`Input::open(path)` SHALL read a file and take its format from the registry by the file's extension, compared without regard to case.
A file whose extension no registered format reads, or with none, SHALL be refused before the file is read.
The refusal SHALL be a problem that names the extension and the extensions the registry accepts.

#### Scenario: A TOML file is opened by its extension

- **WHEN** `app.toml` holds `name = ''` on line 1 and a schema refuses an empty name
- **THEN** `Input::open` followed by `load` fails with one problem on line 1, column 8, for `name`

#### Scenario: An unknown extension is refused

- **WHEN** the registry holds `yaml` and `toml`, and `Input::open` is given `app.ini`
- **THEN** it fails with one problem that reads `unsupported extension .ini; name the file *.toml, *.yaml, or *.yml`, with no line

#### Scenario: A name with no extension is refused

- **WHEN** `Input::open` is given `app`
- **THEN** it fails with one problem that reads `no file extension; name the file *.toml, *.yaml, or *.yml`

### Requirement: Text in memory and a missing feature follow the same rule

`Formats::of(path)` SHALL apply the extension rule of `Input::open`.
`Input::format` SHALL set the format of an input.
With `input-yaml`, `Input::new` and `Input::read` SHALL create YAML inputs whatever name they are given.
A built-in format whose feature is off SHALL not be in `Formats::builtin()`.
A file of its extension SHALL be refused with a problem that names the feature.

#### Scenario: A name never changes the format of text in memory

- **WHEN** `Input::new("app.toml", text)` holds TOML text
- **THEN** it is read as YAML, and `Input::format(&input::TOML)` reads it as TOML

#### Scenario: A YAML file in a TOML-only build

- **WHEN** a build with only `input-toml` calls `Input::open` on `app.yaml`
- **THEN** it fails with one problem that reads `` `.yaml` needs ctl-core's input-yaml feature; name the file *.toml ``, with no line

### Requirement: A TOML problem names its file, line, and column

A TOML parse error, a serde error, and each garde problem SHALL carry:

- the input's name;
- a 1-based line;
- a 1-based column counted in characters;
- a message.

A garde problem SHALL sit on the value of the field it names, or on its
nearest written ancestor.
This SHALL hold for a key at the top level, in a table, in an inline table,
and in an array of tables.

#### Scenario: A top-level key

- **WHEN** `app.toml` has `name = ''` on line 1
- **THEN** the problem is `app.toml:1:8: name: cannot be empty ...`

#### Scenario: A table

- **WHEN** `app.toml` has `[release]` on line 3 and `tag = ''` on line 4
- **THEN** the problem for `release.tag` is on line 4, column 7

#### Scenario: An inline table

- **WHEN** `app.toml` has `owner = { name = '' }` on line 2
- **THEN** the problem for `owner.name` is on line 2, column 18

#### Scenario: An array of tables

- **WHEN** `app.toml` has two `[[outputs]]` tables, and the second holds
  `path = '../outside'` on line 13
- **THEN** the problem for `outputs[1].path` is on line 13, column 8

#### Scenario: Several problems in one file

- **WHEN** `app.toml` breaks four rules
- **THEN** the error lists every problem, each on its own line

#### Scenario: A type error

- **WHEN** `port = 'eighty'` is on line 1 and the field is a `u16`
- **THEN** the problem is on line 1, column 8, and reads
  `invalid type: string "eighty", expected u16`

#### Scenario: A parse error

- **WHEN** line 2 is `labels = ['ship'` and never closes
- **THEN** the problem is on line 2 and has no field

#### Scenario: A field the file leaves out

- **WHEN** a field with a garde rule has a serde default and the file
  omits it
- **THEN** the problem sits on the nearest table that is written

### Requirement: A TOML text is held to the size and nesting limits

A TOML input SHALL be held to `max_reader_input_bytes`, `max_depth`, and
`max_nodes`.
Each limit SHALL be decided by the tiers `Input::limits`, the repository's
`.ctl/input.yaml` with `input-yaml`, the process default, and ctl-core's
stated default.
The limit messages SHALL be the same as for YAML.
Depth counts tables and arrays, and the root
table is 1. Nodes count the root table and every table, array, and value.

#### Scenario: The input size

- **WHEN** an 18-byte TOML text is parsed under `max_reader_input_bytes: 10`
- **THEN** the one problem has no line and reads `is 18 bytes, which exceeds
  max_reader_input_bytes (10); raise limits.max_reader_input_bytes in
  .ctl/input.yaml`

#### Scenario: Depth

- **WHEN** `a = { b = { c = { d = { e = 1 } } } }` is parsed under
  `max_depth: 4`
- **THEN** the problem is on line 1, column 23, and reads `exceeds max_depth
  (4); raise limits.max_depth in .ctl/input.yaml`

#### Scenario: A text at the depth limit

- **WHEN** the same text is parsed under `max_depth: 5`
- **THEN** it parses

### Requirement: A TOML limit sits on the value that crosses it

The depth and node limits SHALL be checked on the parsed tree, at the line and
column of the value that crosses the limit. Every other `Limits` field names
a YAML syntax feature and SHALL have no effect on TOML. The `toml` parser
SHALL keep its own bound of 80 nested levels, which no limit raises.

#### Scenario: Nodes

- **WHEN** a TOML text holds `values` with 30 items under `max_nodes: 20`
- **THEN** the problem is on the 19th item and reads `exceeds max_nodes (20);
  raise limits.max_nodes in .ctl/input.yaml`

#### Scenario: A YAML-only limit

- **WHEN** a TOML text is parsed under `max_aliases: 0`
- **THEN** it parses

#### Scenario: Nesting past the parser's bound

- **WHEN** a TOML text nests arrays 100 deep under `max_depth: 1000`
- **THEN** it fails with the `toml` parser's problem, on a line

### Requirement: Each format is its own feature

`input-toml`, `input-yaml`, `input-jsonc`, and `input-json` SHALL each carry their own format without enabling another format or `validate`.
`Formats::builtin()` SHALL register enabled built-in formats in the order `toml`, `yaml`, `jsonc`, `json`.
`ctl-core`'s `input` feature SHALL enable `input-toml`, `input-yaml`, `input-jsonc`, `input-json`, and `validate`.
`check:features` SHALL compile each format feature alone.

#### Scenario: A consumer of input

- **WHEN** a crate enables `ctl-core` with `features = ["input"]`
- **THEN** `Formats::builtin().names()` yields `["toml", "yaml", "jsonc", "json"]`, and `Input::open`, `Input::open_config`, `Input::parse`, `Input::check`, `Input::load`, and `use_repo_limits` work across all four formats

#### Scenario: A consumer of both formats

- **WHEN** a crate enables `features = ["input-yaml", "input-toml"]`
- **THEN** `Input::open` reads `.yaml`, `.yml`, and `.toml` files

#### Scenario: Individual format features stay isolated

- **WHEN** `ctl-core` is compiled with `--no-default-features --features input-jsonc`
- **THEN** `cargo tree` contains none of `toml`, `yamled`, or `serde-saphyr`

### Requirement: A TOML-only build links no YAML crate and no garde

With default features off and only `input-toml` on, ctl-core's normal
dependencies SHALL include none of `serde-saphyr`, `yamled`, or `garde`.
`check:tree` SHALL fail when one of them appears.

#### Scenario: The dependency tree of a TOML-only build

- **WHEN** `cargo tree --package ctl-core --edges normal
  --no-default-features --features input-toml` runs
- **THEN** its output names no `serde-saphyr`, `yamled`, or `garde`

### Requirement: Validation needs the validate feature

`Input::check` and `Input::load` SHALL exist only with the `validate`
feature. Without it, `Input::parse` SHALL read a text into a type with no
validation.

#### Scenario: A TOML consumer that validates

- **WHEN** a crate enables `features = ["input-toml", "validate"]`
- **THEN** `Input::open` followed by `load` reports each garde problem on its
  line and column

#### Scenario: A TOML consumer that does not validate

- **WHEN** a crate enables only `input-toml`
- **THEN** `Input::parse` reads a TOML text, and `garde` is not compiled

### Requirement: ctl-core states the shared limit defaults

`Limits` SHALL expose `max_reader_input_bytes`, `max_depth`, and `max_nodes`
in every build, with the defaults `Limits::DEFAULT_MAX_READER_INPUT_BYTES`
(268,435,456), `Limits::DEFAULT_MAX_DEPTH` (64), and
`Limits::DEFAULT_MAX_NODES` (250,000). With `input-yaml`, a YAML text SHALL
meet the same three defaults.

#### Scenario: The default depth of a TOML text

- **WHEN** a TOML text nests 65 tables deep and no tier sets `max_depth`
- **THEN** the parse fails naming `max_depth (64)`

#### Scenario: The defaults match the YAML parser

- **WHEN** ctl-core is built with `input-yaml`
- **THEN** each of the three constants equals the YAML parser's own default

### Requirement: A text in memory can name its format

`Input::new_with_format(name, text, format)` SHALL build an input of the given format, a `&'static dyn input::Format`, from text in memory.

#### Scenario: TOML text in memory without YAML

- **WHEN** a TOML-only build calls `Input::new_with_format("app.toml", "name = 'release'", &input::TOML)` and parses it into a type with a `name` field
- **THEN** `name` is `release`

### Requirement: A field path names where a problem sits

ctl-core SHALL export `FieldPath`, a list of steps from the root, each a mapping or table key or a sequence or array index.
A key SHALL be any text, including text that holds `.`, `*`, `/`, or `[`.
With the `validate` feature, `FieldPath` SHALL be buildable from garde's path by reading its parts, and SHALL NOT be built by splitting the printed path.

#### Scenario: A key that holds dots, stars, and slashes

- **WHEN** a path is built from garde's path for the field `vocab[0]` under the key `docs/**/*.md` under `files`
- **THEN** its steps are the keys `files`, `docs/**/*.md`, and `vocab`, then the index 0

#### Scenario: A numeric key stays a key

- **WHEN** garde's path holds the key `2` under `files`
- **THEN** the second step is the key `2`, not the index 2

### Requirement: Input places a path

`Input::place` SHALL take a `FieldPath` and return the 1-based line and a 1-based column counted in characters where the path is written, or where its nearest written ancestor is.
It SHALL add the input's frontmatter offset to the line.
It SHALL return `None` when the text does not parse.
It SHALL exist with `input-yaml` or `input-toml`, and not need `validate`.

#### Scenario: A key that holds dots, stars, and slashes in YAML

- **WHEN** `app.yaml` has `files:` on line 1, `'docs/**/*.md':` on line 2, and `label: ''` on line 3, and the path is `files`, `docs/**/*.md`, `label`
- **THEN** `place` returns line 3, column 12

#### Scenario: A key that holds dots, stars, and slashes in TOML

- **WHEN** `app.toml` has `[files."docs/**/*.md"]` on line 1 and `label = ''` on line 2, and the path is `files`, `docs/**/*.md`, `label`
- **THEN** `place` returns line 2, column 9

#### Scenario: A path the file lacks

- **WHEN** the path names a key the file does not hold under `files`
- **THEN** `place` returns the place of `files`

### Requirement: Placing keeps to the limits in force

`Input::place` SHALL return `None` for a text that goes past the limits in force, as `parse` would refuse it.  
It SHALL NOT give such a text to a parser that has no budget of its own.

#### Scenario: A text over the size limit

- **WHEN** a YAML or TOML input is longer than `max_reader_input_bytes` and `place` is called
- **THEN** `place` returns `None`, and a YAML input has built no document

#### Scenario: Limits that change after a placing

- **WHEN** an input was placed under one set of limits, then the repository file, the process default or `Input::limits` on a clone gives it a set the text goes past, or a set it passes after a refusal
- **THEN** `place` gives the result of the limits in force at that call

#### Scenario: A YAML text over the depth or node limit

- **WHEN** a YAML input nests deeper than `max_depth`, or holds more nodes than `max_nodes`, and `place` is called
- **THEN** `place` returns `None`, and the input keeps no document

### Requirement: A caller builds a placed problem

`Input::problem_at` SHALL take a `FieldPath` and a message and return a `Problem` with the place of the path, the path printed as garde prints a field, and the message.

#### Scenario: A CLI's own check

- **WHEN** a CLI calls `problem_at` for the path `files`, `docs/**/*.md`, `vocab`, index 1
- **THEN** the problem's field is `files.docs/**/*.md.vocab[1]` and its line and column are those of `place`

### Requirement: Input places a key

`Input::place_key` SHALL take a `FieldPath` and return the 1-based line and a 1-based column counted in characters where the last step of the path is written as a key, or where the nearest written ancestor's key is.  
A step that is an index, and the root, SHALL give the place of their value.  
It SHALL add the input's frontmatter offset to the line, and SHALL return `None` for a text that does not parse or goes past the limits in force.

#### Scenario: A key that holds a block mapping in YAML

- **WHEN** `app.yaml` has `files:` on line 1, `'docs/**/*.md':` on line 2 and `label: ''` on line 3, and the path is `files`, `docs/**/*.md`
- **THEN** `place_key` returns line 2, column 3, where `place` returns line 3, column 5

#### Scenario: A scalar value

- **WHEN** the path of the previous scenario ends with `label`
- **THEN** `place_key` returns line 3, column 5, the key, where `place` returns line 3, column 12

#### Scenario: A key in a flow mapping

- **WHEN** a line holds `flow: {styles: [x], vocab: []}` and the path is `flow`, `styles`
- **THEN** `place_key` returns that line and the column of `styles`

#### Scenario: A key in TOML

- **WHEN** `app.toml` has `[files."docs/**/*.md"]` on line 1, and the path is `files`, `docs/**/*.md`
- **THEN** `place_key` returns line 1, column 8, where the key starts

#### Scenario: An item has no key

- **WHEN** the path ends with an index
- **THEN** `place_key` returns what `place` returns

#### Scenario: A path the file lacks

- **WHEN** the path names a key the file does not hold under `files`
- **THEN** `place_key` returns the place of the key `files`

### Requirement: A problem under a flattened field sits where the file writes it

`Input::flattened` SHALL take the `FieldPath` of a schema field that serde flattens into its parent.  
`Input::check` SHALL drop that field's step from each garde path whose leading steps equal the declared path.  
It SHALL then place the problem and print its field from the resulting path.

Each call SHALL add one declaration.  
A problem whose path starts with no declared path SHALL keep garde's printed field and its place.

#### Scenario: A flattened map in YAML

- **WHEN** `ver.yaml` has `assets:` on line 1, `linux-x64:` on line 2 and `files: []` on line 3
- **AND** the schema holds the targets in a flattened map field `targets`, and the input declares `assets`, `targets`
- **THEN** the problem on `files` reads `ver.yaml:3:12: assets.linux-x64.files: must declare at least one file`

#### Scenario: The same schema without the declaration

- **WHEN** the input of the previous scenario declares nothing
- **THEN** the problem reads `ver.yaml:2:3: assets.targets.linux-x64.files: must declare at least one file`, as before

#### Scenario: A flattened map in TOML

- **WHEN** `ver.toml` has `[assets.linux-x64]` on line 1 and `files = []` on line 2, and the input declares `assets`, `targets`
- **THEN** the problem reads `ver.toml:2:9: assets.linux-x64.files: must declare at least one file`

#### Scenario: A key with the flattened field's name

- **WHEN** a target is named `targets`, so garde reports `assets.targets.targets.files`, and the input declares `assets`, `targets`
- **THEN** the printed field is `assets.targets.files`, and the problem sits on that target's `files` line

#### Scenario: Two flattened fields

- **WHEN** the schema also holds its jobs in a flattened map field `jobs` under `ci`, and the input declares both `assets`, `targets` and `ci`, `jobs`
- **THEN** a problem in `ci.lint.files` prints as `ci.lint.files` and sits on that line

### Requirement: Input lists the top-level entries of a text

`Input::top_level` SHALL list the entries of the root mapping or table in the order written.
Each entry SHALL hold the key, the byte range of the value in the text, how the value is written and, when the parser reads it as a string, its text.
It SHALL exist with `input-yaml` or `input-toml`, and not need `validate`.

#### Scenario: Each way a YAML value is written

- **WHEN** `plain: a plain value`, `single: 'it''s'`, a folded and a literal scalar, `number: 12`, `flag: true`, `nothing: null`, `yes_text: yes`, a list and a mapping are the entries
- **THEN** the written styles are plain, single-quoted, folded, literal, plain, plain, plain, plain, collection and collection, and only the strings and `yes` hold a string

#### Scenario: A TOML text

- **WHEN** a TOML text has a basic string, a literal string, a multi-line basic and a multi-line literal string, a number, a date, an array and a table
- **THEN** the written styles are double-quoted, single-quoted, multi-line basic, multi-line literal, plain, plain, collection and collection, and a string under the table is not listed

### Requirement: A key is listed by its text unless it is a collection

A YAML key that is a number, a boolean or a null SHALL be listed by its text as written.
A key that is a sequence, a mapping or an alias SHALL be left out, and a root that is no mapping SHALL give no entries.

#### Scenario: A key that is no scalar and a root that is no mapping

- **WHEN** a YAML text has the keys `1`, `'two'`, a sequence and `z`, or a root that is a sequence, a scalar or empty
- **THEN** the entries are `1`, `two` and `z` for the first, and none for the others

### Requirement: A listed value range excludes what is not the value

The value range SHALL exclude an anchor and a tag before a YAML value, SHALL include the quotes of a quoted string and the header of a block scalar, and SHALL be `*name` for an alias.

#### Scenario: An anchor, an alias and a tag

- **WHEN** the entries are `a: &x text`, `b: *x`, `c: !!str 12` and `d: &y !!str t`
- **THEN** the value ranges read `text`, `*x`, `12` and `t`, the alias is written as an alias, and every entry holds its string

### Requirement: Listing follows the limits of parsing

The text SHALL pass the limits in force, and a refusal SHALL be the error that `Input::parse` gives, with the same wording.
A YAML repeated key, merge key, `.inf`, `-.inf` and `.NaN` SHALL be entries and SHALL NOT refuse the text.  
A YAML input SHALL share the yamled document with `Input::place`.

#### Scenario: A refusal is the parse refusal

- **WHEN** a YAML text goes past `max_depth`
- **THEN** `top_level` gives the error `parse` gives, and it names `max_depth`

#### Scenario: What parse refuses and the listing does not

- **WHEN** a YAML text holds a repeated key, a merge key, or `.inf`, `-.inf` and `.NaN` as values
- **THEN** `top_level` lists every entry, and `Input::parse` still refuses each

#### Scenario: One document for placing and listing

- **WHEN** a YAML input lists its entries and then places a path
- **THEN** the yamled document is built once

### Requirement: A config field keeps its YAML tag

`ctl_core::input::Tagged` SHALL be serde-saphyr's `Tagged<T>`.  
`Input::parse` SHALL read a field of type `Tagged<T>` as the value of `T` and the node's tag, local tags such as `!override` as written.  
An untagged enum inside `Tagged<T>` SHALL read the plain value of a tagged node, never a map from the tag to the value.

#### Scenario: A tagged list into an untagged enum

- **WHEN** a schema field `styles` has the type `Tagged<Setting>`, where `Setting` is an untagged enum with a list variant
- **AND** the file holds `styles: !override [Acme]`
- **THEN** the field reads as the list `[Acme]` with the tag `!override`

#### Scenario: A value with no tag

- **WHEN** the same file holds `styles: [Acme]`
- **THEN** the field reads as the list `[Acme]` with no tag

### Requirement: The tree is read once per input

An `Input` SHALL keep the tree it reads.
It SHALL read its text again only when the limits in force change.
It SHALL also read it again when `parse` needs a strict tree and only a listing tree is kept.
A tree read for `parse` SHALL also serve `place`, `place_key`, `check` and `top_level`.
A listing tree SHALL never serve `parse`.

#### Scenario: Two placings

- **WHEN** `place` is called twice on one input of any format
- **THEN** the second call reuses the tree the first read

#### Scenario: A load

- **WHEN** `load` parses a YAML text and places a problem garde reports
- **THEN** the text is read into the tree once

#### Scenario: A parse after a listing

- **WHEN** `top_level` lists a YAML text that holds `prefix: a` and `prefix: b`, and `parse` runs on the same input
- **THEN** the parse reads a strict tree and fails with one problem that reads `` duplicate key `prefix` ``

### Requirement: Problems use one message set

Every problem SHALL have one problem type.
The types are syntax, duplicate key, merge key, expected kind, invalid value, unknown field, unknown variant, missing field, limit and alias.
It SHALL be worded by `input::Messages`, whose English default names no parser option.
`set_messages` SHALL replace the wording for the process without changing a problem's type, line or column.

#### Scenario: A duplicate key

- **WHEN** a YAML text holds `prefix: a` on line 1 and `prefix: b` on line 2
- **THEN** parsing fails with one problem on line 2 that reads `` duplicate key `prefix` ``

### Requirement: A type's own refusal keeps its text

An error a type's own `Deserialize` raises SHALL be an invalid value that keeps the type's text.
It SHALL sit at the node whose read raised it.

#### Scenario: A type's own refusal

- **WHEN** a YAML text holds `port: 0` on line 2 and `port` is a newtype whose `try_from` refuses 0 with `port must not be 0`
- **THEN** parsing fails with one problem on line 2 for `port` that reads `port must not be 0`

### Requirement: A missing field sits on the key that holds its mapping

A missing field SHALL be placed on the key whose value is the mapping that lacks it.
When the root mapping lacks it, it SHALL be placed on line 1, in every format.

#### Scenario: A missing nested field

- **WHEN** a YAML text holds `server:` on line 3 with a mapping below it that lacks the required `port`
- **THEN** parsing fails with one problem on line 3 that reads `` missing field `port` ``

### Requirement: JSONC input format

`ctl-input` SHALL provide a `JSONC` format behind the `jsonc` feature (re-exported by `ctl-core` behind `input-jsonc`).
Its format name SHALL be `"jsonc"` and its extension `"jsonc"`.
It SHALL parse RFC 8259 JSON plus `//` line comments, `/* ... */` block comments, and trailing commas in arrays and objects with zero extra crate dependencies.

#### Scenario: Comments and trailing commas parse cleanly

- **WHEN** `Input::new_with_format("app.jsonc", text, &JSONC)` reads an object containing `//` comments, multiline `/* ... */` comments, comment tokens inside double-quoted strings, and trailing commas in arrays and objects
- **THEN** parsing succeeds, string values keep literal `//` and `/*` characters intact, and errors after multiline comments report exact line and column positions

#### Scenario: Unclosed block comment is refused at its opening span

- **WHEN** a `.jsonc` input contains an unclosed `/*` block comment starting on line 3, column 3
- **THEN** parsing fails with `"a block comment is not closed"` at line 3, column 3

#### Scenario: Strict JSON stays unchanged

- **WHEN** `JSON` reads input containing `//`, `/* ... */`, or a trailing comma
- **THEN** parsing fails as a syntax error

### Requirement: Uniform `.config/<stem>.<ext>` discovery

`ctl-input` SHALL export `CONFIG_DIR = ".config"`, `Formats::discover`, `Formats::open_config`, `Input::discover_config`, and `Input::open_config` to resolve `<root>/.config/<stem>.<ext>` across registered formats.

#### Scenario: Single config file in any supported format opens

- **WHEN** `<root>/.config/ver.toml`, `.config/ver.yaml`, `.config/ver.yml`, `.config/ver.jsonc`, or `.config/ver.json` is the sole file for stem `"ver"`
- **THEN** `Input::open_config(root, "ver")` opens it with the matching format

#### Scenario: Missing config returns NotFound naming default TOML path

- **WHEN** `<root>/.config/` has no file matching stem `"ver"` under `Formats::builtin()`
- **THEN** `Input::open_config(root, "ver")` returns an `InputError` with `io_failure() == Some(ErrorKind::NotFound)` whose name ends with `.config/ver.toml` and lists accepted extensions

#### Scenario: Conflicting config files for the same stem fail

- **WHEN** both `<root>/.config/ver.toml` and `<root>/.config/ver.yaml` exist
- **THEN** `Formats::discover` and `Input::open_config` fail with `"multiple config files found"` naming both paths
