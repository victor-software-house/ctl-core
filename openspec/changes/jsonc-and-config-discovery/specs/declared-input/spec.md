# Delta for Declared Input

## ADDED Requirements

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

## MODIFIED Requirements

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
