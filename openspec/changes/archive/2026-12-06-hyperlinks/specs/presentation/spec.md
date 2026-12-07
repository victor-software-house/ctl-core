# Spec Delta

## ADDED Requirements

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
