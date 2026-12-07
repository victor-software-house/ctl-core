# Spec Delta

## ADDED Requirements

### Requirement: Hyperlinks are decided per stream, after colour

A stream SHALL show hyperlinks only when it writes colour.
When it does, `FORCE_HYPERLINK` set, non-empty, and not `0` or `false` SHALL turn them on, and `0` or `false` SHALL turn them off.
Otherwise a terminal on the allow-list SHALL show them: `TERM_PROGRAM` of `iTerm.app`, `WezTerm`, `vscode`, `ghostty`, or `rex`; `TERM` of `xterm-kitty`, `xterm-ghostty`, or `xterm-rex`; `VTE_VERSION` of 5000 or more; or a non-empty `WT_SESSION`.

#### Scenario: An allow-listed terminal

- **WHEN** stdout is a terminal with colour on and `TERM_PROGRAM=WezTerm`
- **THEN** `Terminal::hyperlinks` is true

#### Scenario: A terminal off the list

- **WHEN** stdout is a terminal with colour on, `TERM=xterm-256color`, and no other variable is set
- **THEN** `Terminal::hyperlinks` is false, and `FORCE_HYPERLINK=1` makes it true

#### Scenario: Forced off

- **WHEN** `FORCE_HYPERLINK=0` and `TERM_PROGRAM=iTerm.app`
- **THEN** `Terminal::hyperlinks` is false

#### Scenario: Colour off

- **WHEN** stdout is a pipe with no colour, and `FORCE_HYPERLINK=1` and `TERM_PROGRAM=WezTerm` are set
- **THEN** the output holds no ESC byte

#### Scenario: A pipe with colour forced

- **WHEN** stdout is a pipe, `--color always` is given, and `FORCE_HYPERLINK=1` is set
- **THEN** a linked span is written as a hyperlink

### Requirement: The encoder writes a link around its span

With hyperlinks on, the encoder SHALL write `ESC ] 8 ; ; URL ESC \` before a linked span and `ESC ] 8 ; ; ESC \` after it, and only where the link changes between spans.
It SHALL close a link still open at the end of a line.
With hyperlinks off, or with no colour depth, it SHALL write the text alone.

#### Scenario: A link in a sentence

- **WHEN** a line of the word see, a span `notes` linked to `https://example.test/n`, and the word now is encoded with links on
- **THEN** the output is see, the open sequence, `notes`, the close sequence, and now

#### Scenario: A link wrapped over two lines

- **WHEN** a linked span wraps onto two lines and is encoded with links on
- **THEN** each line holds one open and one close sequence

#### Scenario: Links off

- **WHEN** the same line is encoded with links off
- **THEN** the output is `see notes now`
