## ADDED Requirements

### Requirement: Repository configuration discovery under `.config/` with optional root fallback

`ctl-input` SHALL export `CONFIG_DIR = ".config"` and `ConfigLocator` across all enabled formats.
`ConfigLocator::new(name)` SHALL check `<root>/.config/<name>.<ext>` (ordered with `.toml` first) and `<root>/<name>.<ext>` when `allow_root(true)` is set.
`find` and `open` SHALL return `Ok(None)` when absent, the match when unique, or an `InputError` listing all conflicts when multiple exist.
`resolve` and `open_or_explicit` SHALL use an explicit path directly.

#### Scenario: Discovers `.config/<name>.toml` by default

- **WHEN** a repository contains `.config/ver.toml` and no other `ver.*` candidate
- **THEN** `ConfigLocator::new("ver").find(root)` returns `Ok(Some(<root>/.config/ver.toml))` and `open(root)` opens it as TOML

#### Scenario: Root configuration is opt-in

- **WHEN** a repository contains only `ver.toml` at its root
- **THEN** `ConfigLocator::new("ver").find(root)` returns `Ok(None)` and `ConfigLocator::new("ver").allow_root(true).find(root)` returns `Ok(Some(<root>/ver.toml))`

#### Scenario: Competing `.config/` and root files are refused

- **WHEN** a repository contains both `.config/ver.toml` and `ver.toml`
- **THEN** `ConfigLocator::new("ver").allow_root(true).find(root)` returns an `InputError` naming both `.config/ver.toml` and `ver.toml`

#### Scenario: Competing format extensions are refused

- **WHEN** a repository contains both `.config/ver.toml` and `.config/ver.yaml`
- **THEN** `ConfigLocator::new("ver").find(root)` returns an `InputError` naming both `.config/ver.toml` and `.config/ver.yaml`

#### Scenario: Explicit path overrides discovery and ambiguity

- **WHEN** a repository contains both `.config/ver.toml` and `ver.toml`, and `open_or_explicit(root, Some(custom_path))` is called
- **THEN** `custom_path` is opened directly without failing on the competing repository files

## MODIFIED Requirements

### Requirement: Input limits are overridable field by field in tiers

`Input::parse` SHALL take each limit from the highest tier that sets it:

1. the call's `Input::limits`;
2. the repository's `limits` table in `.config/input.<ext>` (default `REPO_FILE`, `.config/input.toml` when `input-toml` is enabled), located via `ConfigLocator::new("input")` by `use_repo_limits`;
3. the process default from `set_default_limits`;
4. ctl-core's default for shared fields, and serde-saphyr's for YAML-only fields.

#### Scenario: The process default applies

- **WHEN** `set_default_limits` sets `max_depth: 4` and a text nests six deep
- **THEN** the parse fails naming `max_depth (4)`

#### Scenario: The repository beats the process

- **WHEN** `REPO_FILE` sets `max_depth = 8` under `limits` and `use_repo_limits(root)` ran
- **THEN** the six-deep text parses

#### Scenario: The call beats the repository

- **WHEN** the input also carries `limits(Limits { max_depth: Some(5), .. })`
- **THEN** the parse fails naming `max_depth (5)`

#### Scenario: An unset field falls through

- **WHEN** the process sets `max_nodes: 20` and the repository sets only
  `max_depth`
- **THEN** a 30-item sequence fails naming `max_nodes (20)`

#### Scenario: A repository file with an unknown field

- **WHEN** `REPO_FILE` sets `max_dept = 8` under `limits`
- **THEN** `use_repo_limits` fails naming `REPO_FILE` and `max_dept`

#### Scenario: The tiers of a TOML-only build

- **WHEN** a build with only `input-toml` sets `max_depth: 4` as the process
  default, installs `.config/input.toml` with `[limits] max_depth = 80` via
  `use_repo_limits`, and sets `max_depth: 5` on the call
- **THEN** the call overrides the repository, the repository overrides the process default, and `use_repo_limits` returns `max_depth` as loosened above 64

#### Scenario: Conflicting repository limits files are refused

- **WHEN** a repository contains both `.config/input.yaml` and `.config/input.yml`
- **THEN** `use_repo_limits(root)` fails with an `InputError` naming the ambiguity

### Requirement: A limit error shows how to raise the limit

A refusal caused by a limit SHALL name the file, the line when known, the
limit's field and value, and `raise limits.<field> in <REPO_FILE>` across every
enabled format feature.
A limit hit while reading the repository limits file itself SHALL point at the
tool's process default instead.

#### Scenario: Depth

- **WHEN** `deep.yaml` nests six deep under `max_depth: 4`
- **THEN** the error reads `deep.yaml:<line>:<column>: exceeds max_depth (4);
  raise limits.max_depth in <REPO_FILE>`

#### Scenario: Text already in memory

- **WHEN** an 18-byte text is parsed under `max_reader_input_bytes: 10`
- **THEN** the one problem has no line and reads `is 18 bytes, which exceeds
  max_reader_input_bytes (10); raise limits.max_reader_input_bytes in
  <REPO_FILE>`

#### Scenario: A limit hit while reading the repository file

- **WHEN** the process sets `max_depth: 1` and `REPO_FILE` nests two deep
- **THEN** `use_repo_limits` fails with `raise max_depth in the tool's process
  default, which reads <REPO_FILE>`

#### Scenario: A limit in a TOML-only build

- **WHEN** a build with only `input-toml` parses
  `a = { b = { c = { d = { e = 1 } } } }` under `max_depth: 4`
- **THEN** the problem is on line 1, column 23, and reads `exceeds max_depth
  (4); raise limits.max_depth in .config/input.toml`
