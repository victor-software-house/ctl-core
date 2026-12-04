# Proposal

## Motivation

A CLI on ctl-core prints a folder, a transcript path, or a URL as plain text.
The reader copies it by hand, though a terminal can open it on a click.
[`Span`][span] carries no link, so a CLI that wants one writes the OSC 8 escape itself.
Layout would then count the escape bytes as width, and the colour policy would not know about it.

[Design decision 4][design-4] already says a span carries an optional link, and decision 5 says the encoder opens and closes it.
CTC-035 left both out with panels and trees.
The maintainer asked for clickable links first, for rawr's folders and transcript files and for any URL a CLI prints (operator, 2026-11-30).

This change belongs to the ledger row CTC-073, split out of [CTC-035][ledger].

## Changes

1. ctl-text: `Span` gains an optional `Link`, a validated `http`, `https`, or `file` URL.
   `Link::file` builds a `file://` link from an absolute path.
   Wrapping and cutting keep the link on every fragment, and no width counts it.
2. ctl-term: `Terminal::hyperlinks` decides per stream.
   Links are on only where colour is on, then for `FORCE_HYPERLINK` or an allow-list of terminals.
   `Encoder` writes the OSC 8 pair around a linked span, closes an open link at the end of every line, and writes none when links are off.
3. ctl-core: `document::Text::link` and `file_link` add a linked span, and the renderers pass it to ctl-text.
   The `document` feature now depends on `ctl-text`, for `Link`.
   Every format but pretty prints the text alone.
4. The change is additive: no public item is removed or changes meaning.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `styled-text`: a span can carry a validated link that wrapping and cutting keep.
- `terminal-output`: hyperlinks are decided per stream and written only by the encoder.
- `presentation`: a document span can carry a link, which only pretty output with colour writes.

## Impact

1. Code: `crates/text/src/link.rs`, `span.rs`, `line.rs`, `text.rs`, `wrap.rs`; `crates/term/src/hyperlink.rs`, `encode.rs`, `terminal.rs`, `console.rs`; `crates/core/src/document.rs` and `render.rs`.
2. Size: the `document` tier takes `ctl-text`, so each `check:size` tier moves; the budgets rise by the measured amount.
3. Not changed: panels, trees, and columns, which stay in CTC-035; the piped headings; and the OSC 8 stripping of input in `usage/plain.rs`.
4. Release: a `ctl-core: patch` changeset, in the 0.8.0 candidates.

[ledger]: ../../../tasks.yaml
[span]: ../../../crates/text/src/span.rs
[design-4]: ../archive/2026-11-10-terminal-render-engine/design.md#4-the-style-type-is-anstylestyle
