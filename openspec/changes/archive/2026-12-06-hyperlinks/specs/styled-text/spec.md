# Spec Delta

## ADDED Requirements

### Requirement: A link is a validated URL

A `Link` SHALL be an `http`, `https`, or `file` URL of at most 2083 bytes, made of printable ASCII only.
It SHALL refuse any character that `is_unsafe` refuses.
`Link::file` SHALL build a `file://` link with an empty host from an absolute path, and SHALL percent-encode every byte but `/` and the unreserved characters.

#### Scenario: A refused scheme

- **WHEN** a link is built from `javascript:alert(1)`
- **THEN** it is refused as a scheme error

#### Scenario: An escape byte in a URL

- **WHEN** a link is built from `https://example.test/` followed by an ESC byte and `\`
- **THEN** it is refused as an unsafe character

#### Scenario: A space or a non-ASCII character

- **WHEN** a link is built from `https://example.test/a b` or `https://example.test/café`
- **THEN** each is refused as unencoded

#### Scenario: A link of 2084 bytes

- **WHEN** a link is built from an `https` URL of 2084 bytes
- **THEN** it is refused as too long, and one of 2083 bytes is accepted

#### Scenario: A file link

- **WHEN** `Link::file` takes `/Users/ana/My Docs/café.txt`
- **THEN** the link is `file:///Users/ana/My%20Docs/caf%C3%A9.txt`

#### Scenario: A relative path

- **WHEN** `Link::file` takes `notes.txt`
- **THEN** it is refused as a relative path

### Requirement: A link adds no width and stays with its text

A span SHALL carry an optional link, and the width of text SHALL NOT count it.
Two neighbouring spans SHALL join only when their styles and links are equal.
Wrapping and cutting SHALL keep the link on every fragment of a linked span, and on an ellipsis that replaces its text.

#### Scenario: A linked span wraps

- **WHEN** a linked span of `alpha beta gamma delta epsilon` renders at width 11
- **THEN** the three lines have the widths they have without the link, and every span of each line carries the link

#### Scenario: A cut linked line

- **WHEN** a linked line of `a long title that is cut` is cut to 10 cells
- **THEN** the line is `a long ti…`, and the text and the ellipsis carry the link

#### Scenario: Neighbours with different links

- **WHEN** two spans of one style hold `a` linked and `b` unlinked
- **THEN** they stay two spans
