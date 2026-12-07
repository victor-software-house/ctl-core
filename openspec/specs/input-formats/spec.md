# input-formats Specification

## Purpose

Provide an open `ctl-input` format registry (`Format` and `Formats`) that reads TOML, YAML, JSONC, JSON, and consumer-defined formats into one span-located tree for deserialization, validation, discovery, and line-accurate diagnostics.

## Requirements

### Requirement: Every format reads its text into one located tree

An input format SHALL read its text into ctl-input's located tree.
In the tree, every node SHALL keep its byte span.
Every scalar SHALL keep its processed value, style and tag, and every mapping its key and value nodes in source order.

Placing a path, listing top-level entries, checking with garde and reading a typed value SHALL each work on the tree.
They SHALL work the same for every format.

#### Scenario: The same field in two formats

- **WHEN** `app.yaml` holds `name: ''` on line 2 and `app.toml` holds `name = ''` on line 2, and a schema refuses an empty name
- **THEN** `load` fails on each with one problem for `name` on line 2, worded the same

### Requirement: A CLI adds an input format

`input::Format` SHALL be a public, object-safe trait with a name and the file extensions it reads.
It SHALL have a `read` from text to the tree under the limits in force.
A strict reading SHALL refuse duplicate and merge keys, and a listing reading SHALL keep them.
It SHALL have a `resolve` of one scalar for the type the field needs.

A format a CLI writes SHALL be read, placed, listed and checked exactly as the built-in formats are.

#### Scenario: A CLI's own format

- **WHEN** a CLI registers a format named `kv` that reads `.kv` files of `key=value` lines, and `app.kv` holds `port=x` on line 3
- **THEN** `Input::open` reads `app.kv`, and loading it into a type with a `port: u16` field fails with one problem on line 3 for `port`

### Requirement: The registry is found through tiers

`input::Formats` SHALL hold formats in order, with `builtin()` holding `toml`, `yaml`, `jsonc`, and `json` as their features allow, and `add`, `replace`, `remove`, `get` and `of(path)`.
`Input::open` SHALL take its format from the process default set by `set_default_formats`, else from `Formats::builtin()`.
`Formats::open(path)` SHALL read a file through the registry it is called on, whatever the process default is.
`App::input_formats` SHALL set the process default before the command runs.

#### Scenario: A process default

- **WHEN** a CLI calls `set_default_formats(Formats::builtin().remove("toml"))` and then `Input::open("app.toml")`
- **THEN** it fails with one problem that names `.toml` as unsupported and lists `*.yaml` and `*.yml`

#### Scenario: A registry of the call

- **WHEN** a CLI calls `Formats::builtin().add(&KV).open("app.kv")` and the process default holds no `kv`
- **THEN** it reads `app.kv` with the `kv` format

#### Scenario: An empty registry

- **WHEN** an input's registry is `Formats::empty()`
- **THEN** `Input::open` refuses every extension, and `Input::new_with_format` still reads with the format it is given

### Requirement: Each format resolves its own scalars

A typed field SHALL have the input's format resolve each scalar for the type the field needs.

YAML SHALL resolve by vsh-serde-saphyr's rules.
Only `true` and `false` in any of their three spellings fill a bool.
A quoted number fills a number field.

TOML SHALL resolve by syntax.
A TOML string fills only a string field, and a TOML number only a number field.

#### Scenario: A quoted number in YAML

- **WHEN** a YAML text holds `port: "8080"` and the field is `u16`
- **THEN** the field reads 8080

#### Scenario: A quoted number in TOML

- **WHEN** a TOML text holds `port = "8080"` on line 1 and the field is `u16`
- **THEN** loading fails with one problem on line 1, column 8, for `port`

#### Scenario: A YAML 1.1 boolean

- **WHEN** a YAML text holds `enabled: yes` and the field is `bool`
- **THEN** loading fails with one problem for `enabled` that reads `expected true or false`

### Requirement: An alias expands in the format's reader

A format with aliases SHALL expand each alias while it reads, under its own limits, so the tree SHALL hold no alias node.

A replayed node SHALL keep the span of the node it copies.
It SHALL also keep the span of the outermost alias that brought it, and every node beneath it SHALL inherit that span.
A problem in a replayed node SHALL sit at the alias and name where its value is defined.

#### Scenario: An alias past the limit

- **WHEN** a YAML text holds three aliases and `max_aliases` is 2
- **THEN** reading it fails with one problem that names `max_aliases`

#### Scenario: A bad value through an alias

- **WHEN** a YAML text defines `&port x` on line 1 and uses `*port` on line 4 for a `u16` field
- **THEN** loading fails with one problem on line 4 that names line 1 as where the value is defined

### Requirement: Replayed nodes count against the replay limits

Every node an alias replays SHALL count against the reader's replay limits as it is read.
The YAML replay limits SHALL be the `Limits` fields `max_total_replayed_events`, `max_replay_stack_depth` and `max_alias_expansions_per_anchor`, set through the same tiers as every other limit.

#### Scenario: Nested aliases

- **WHEN** `max_total_replayed_events` is 1,000 and every other limit keeps its default
- **AND** a YAML text defines nine anchors, each a list of ten aliases of the one before
- **THEN** reading it fails with one problem that names `max_total_replayed_events`, before the expanded tree is built

### Requirement: Tagged reads a tag beside its value

`input::Tagged<T>` SHALL read a node's tag and its value read without the tag, with a local tag spelled as written, such as `!override`.
A tag inside a value serde buffers, such as an untagged enum or a flattened field, SHALL not be passed on.

#### Scenario: An override tag

- **WHEN** a YAML text holds `code_span_size: !override 0` and the field is `Tagged<u64>`
- **THEN** the field reads value 0 with the tag `!override`

### Requirement: JSON is a built-in input format

ctl-input SHALL provide a `JSON` format named `json` that reads files with the extension `json`.
`Formats::builtin()` SHALL hold it when ctl-input's `json` feature is on.
ctl-core's `input-json` feature SHALL turn that feature on, and so SHALL ctl-core's `input` feature.

#### Scenario: A JSON config file

- **WHEN** a CLI built with `input-json` calls `Input::open("app.json")` on a file that holds `{"port": 8080}`, and loads it into a type with a `port: u16` field
- **THEN** the field reads 8080

#### Scenario: JSON is off

- **WHEN** a CLI built without `input-json` (for example with only `input-yaml` and `input-toml`) calls `Input::open("app.json")`
- **THEN** it fails with one problem that names `.json` as unsupported

### Requirement: JSON reads by the strict RFC 8259 grammar

The JSON format SHALL read only text that RFC 8259 allows, with no option that loosens it.
It SHALL refuse comments, trailing commas, single quotes, unquoted keys, whitespace other than space, tab, line feed and carriage return, a raw control character inside a string, a lone surrogate escape, and any number RFC 8259 does not allow.
A syntax error SHALL be one problem at the token that broke the grammar, worded with no parser names.

#### Scenario: A trailing comma

- **WHEN** `app.json` holds `{"a": 1,}` on line 1
- **THEN** reading it fails with one problem on line 1, column 9

#### Scenario: A leading zero

- **WHEN** `app.json` holds `{"port": 08080}` on line 1
- **THEN** reading it fails with one problem on line 1, column 10

### Requirement: A JSON text holds one value

The JSON format SHALL refuse an empty text and any text after the root value.
It SHALL skip a leading byte-order mark, and the mark SHALL count as no column.

#### Scenario: Text after the value

- **WHEN** `app.json` holds `{} {}` on line 1
- **THEN** reading it fails with one problem on line 1, column 4, that reads `text after the value`

#### Scenario: A byte-order mark

- **WHEN** `app.json` starts with U+FEFF and then holds `{"port": "x"}` on line 1, and the field is `u16`
- **THEN** loading fails with one problem on line 1, column 10

### Requirement: Each JSON scalar keeps its span and syntax

Every JSON value and every key SHALL be a node with its byte span, a string's span including its quotes.
An object SHALL keep its entries in written order.
A number SHALL keep its source text as its value, with the syntax `Integer` when it has no fraction or exponent and `Float` otherwise.
`null` SHALL have the syntax `Null`.

#### Scenario: A number keeps its text

- **WHEN** a JSON text holds `{"id": 18446744073709551616}` and the field is `u128`
- **THEN** the field reads 18446744073709551616

### Requirement: JSON scalars resolve by their syntax

The JSON format SHALL resolve a scalar by its syntax and never by its text.
A string SHALL fill only a string field.
An integer SHALL fill an integer field that holds it, and a float field.
A float SHALL fill a float field when `f64` holds it finitely.
`true` and `false` SHALL fill only a bool field.
`null` SHALL fill a unit field, and an optional field SHALL read it as none.

#### Scenario: A quoted number

- **WHEN** a JSON text holds `{"port": "8080"}` on line 1 and the field is `u16`
- **THEN** loading fails with one problem on line 1, column 10, that reads `expected an integer`

#### Scenario: A null for an optional field

- **WHEN** a JSON text holds `{"name": null}` and the field is `Option<String>`
- **THEN** the field reads none

#### Scenario: A float too large

- **WHEN** a JSON text holds `{"ratio": 1e400}` and the field is `f64`
- **THEN** loading fails with one problem for `ratio` that reads `expected a float`

### Requirement: A strict JSON reading refuses a duplicate key

Keys SHALL compare after their escapes are decoded.
A strict reading SHALL refuse the second of two equal keys in one object, with one problem on the second key that names it.
A listing reading SHALL keep both entries.

#### Scenario: An escaped duplicate

- **WHEN** `app.json` holds `{"name": "a",` on line 1 and `"\u006eame": "b"}` on line 2
- **THEN** loading fails with one problem on line 2, column 1, that reads ``duplicate key `name` ``

#### Scenario: Listing keeps both

- **WHEN** the same text is listed with `top_level`
- **THEN** it lists two entries named `name`, on lines 1 and 2

### Requirement: JSON reads under the shared limits

The JSON format SHALL apply `max_reader_input_bytes` before it reads the first token, `max_depth` when it opens an array or object, and `max_nodes` when it adds a node.
Each SHALL be set through the same tiers as for YAML and TOML, and a refusal SHALL name the field.

#### Scenario: Nesting past the depth limit

- **WHEN** `max_depth` is 8 and a JSON text nests nine arrays
- **THEN** reading it fails with one problem at the ninth `[` that names `max_depth`

### Requirement: The JSON reader passes JSONTestSuite

The JSON format SHALL read every `y_` file of JSONTestSuite at commit 1ef36fa except the two duplicate-key files, which a strict reading SHALL refuse.
It SHALL refuse every `n_` file.
Each `i_` file SHALL have one recorded verdict that a test checks.

#### Scenario: The suite

- **WHEN** the conformance test reads each of the 318 files of `test_parsing` through `Input`
- **THEN** every outcome matches its verdict, and a file without a verdict fails the test
