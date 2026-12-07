# keyed-enums Specification

## Purpose

Read and write externally tagged enums whose variant is named by a key inside the same mapping, directly from ctl-input's located tree without serde's content buffer.

## Requirements

### Requirement: A keyed enum reads its variant from a key in its own mapping

ctl-input SHALL read a `Keyed<T>` from a mapping whose `T::KEY` entry names the variant.
It SHALL read the other entries as that variant's fields, without serde's `Content` buffer.

#### Scenario: A struct variant

- **WHEN** `#[serde(rename_all = "lowercase")] enum Source { Git { url: String, depth: u8 }, Path { dir: String } }` implements `VariantKey` with `KEY = "type"`, and a YAML document reads `source: {type: git, url: x, depth: '3'}` into `Keyed<Source>`
- **THEN** the value is `Source::Git { url: "x", depth: 3 }`, with `depth` resolved by YAML's scalar rules

#### Scenario: The same variant in TOML and JSON

- **WHEN** TOML reads `[source]` with `type = "git"`, `url = "x"` and `depth = 3`, and JSON reads `{"source": {"type": "git", "url": "x", "depth": 3}}`
- **THEN** both values are `Source::Git { url: "x", depth: 3 }`

#### Scenario: A unit variant

- **WHEN** the same `Source` enum also has a unit variant `Empty`, and the document reads `source: {type: empty}`
- **THEN** the value is `Source::Empty`

### Requirement: Each fault of a keyed enum sits on its own node

Each fault SHALL sit on its own node.
A missing key sits on the mapping, an unknown variant on the key's value, and a bad field on that field.

#### Scenario: An unknown variant

- **WHEN** the document reads `source: {type: svn, url: x}`
- **THEN** the refusal sits on `svn` and names `git`, `path` and `empty`

#### Scenario: A bad field

- **WHEN** the document reads `source: {type: git, url: x, depth: lots}`
- **THEN** the refusal sits on `lots`

#### Scenario: Another Deserializer

- **WHEN** serde_json reads the same mapping into `Keyed<Source>`
- **THEN** it fails with an error that names ctl-input

### Requirement: A keyed enum writes the shape it reads

`Keyed<T>` SHALL serialize to a mapping with `T::KEY` first and the variant's fields after it.

#### Scenario: Round trip

- **WHEN** `Keyed(Source::Git { url: "x".into(), depth: 3 })` is written as JSON and read back through ctl-input
- **THEN** the JSON is `{"type":"git","url":"x","depth":3}` and the value read back is equal
