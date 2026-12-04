# Design

## Context

[proposal.md](proposal.md) gives the reasons.
The [archived render-engine design][engine] settled that a span carries a link (decision 4) and that the encoder writes it when links are on (decision 5).
It left the code out.
This change writes it, with the decisions the engine left open.

## Goals / Non-Goals

**Goals:**

1. A link travels from a document to the encoder without layout counting it or splitting it from its text.
2. A link reaches a stream only where the stream shows it, so captured output stays clean.

**Non-Goals:**

1. Panels, trees, and columns, which stay in CTC-035.
2. Reading links from input: `usage/plain.rs` keeps stripping OSC 8 from clap's help text.
3. A flag to turn links on or off: the variable and the colour mode cover it.

## Decisions

### 1. A link is a validated URL with its own type

`Link` accepts `http`, `https`, and `file`, compared without case.
It refuses a character that `unsafe_chars::is_unsafe` refuses, and any other character outside printable ASCII, a space included.
The OSC 8 specification asks for bytes 32 to 126 only, with the rest percent-encoded ([specification][osc8]).
It caps a link at 2083 bytes, the limit VTE and iTerm2 apply.

A caller percent-encodes; `Link::file` does it for a path.
A relative path is an error, because making it absolute reads the current directory and ctl-text reads no process state.

Alternatives:

1. **Accept any string and escape at write time.** It lost because a stray ESC or BEL in a URL ends the sequence early and writes whatever follows.
   Validation at construction keeps the encoder free of checks, as decision 7 does for text.
2. **Percent-encode inside `Link::new`.** It lost because the right encoding depends on what is already encoded.

### 2. Every join compares the link

A span joins its neighbour only when style and link are equal, in `Line::push`, `Line::append`, and `Text`.
A piece keeps a reference to its span's link, so wrapping puts the link on every line a span reaches.
A cut keeps the link on the cut text and on the ellipsis, as it keeps the style.
A combining mark that continues the last cluster of the span before it joins that span and takes its link, as it takes its style.

### 3. The terminal decides, and colour comes first

`Terminal::hyperlinks` is `true` only when colour is on.
Then `FORCE_HYPERLINK` set, non-empty, and not `0` or `false` turns links on, and `0` or `false` turns them off.
Otherwise an allow-list decides: `TERM_PROGRAM` of `iTerm.app`, `WezTerm`, `vscode`, `ghostty`, or `rex`; `TERM` of `xterm-kitty`, `xterm-ghostty`, or `xterm-rex`; `VTE_VERSION` of 5000 or more; or `WT_SESSION` set.
The crate docs name the source of each entry.
Rex's [settings reference][rex] describes its OSC 8 links, which covers `rex` and `xterm-rex`.
Ghostty's [OSC 8 page][ghostty] covers `ghostty` and `xterm-ghostty`.

Alternatives:

1. **Take `supports-hyperlinks`.** It lost: the repository adds no dependency for 40 lines, and the crate's list lacks `rex`.
2. **Links follow the tty check.** It lost because a pipe with forced colour would then differ from a terminal with colour off, and the rule "plain output carries no escape" would need a second case.

### 4. The encoder writes the pair, and the string render follows colour

`Encoder::hyperlinks(Hyperlinks)` takes a `#[non_exhaustive]` enum, not a bool.
It writes `ESC ] 8 ; ; URL ESC \` before a linked span and `ESC ] 8 ; ; ESC \` after it, only where the link changes.
It closes an open link at the end of every line, as it resets a style, so each line stands alone.
An encoder with no colour depth writes no escape of any kind, a link included.
`Console` passes `Terminal::hyperlinks` through.

`Document::render` asks no stream and reads no variable, so it cannot use `Terminal`.
`ColorMode::Always` there writes links, and every other mode writes none.

Alternative: a `RenderOptions` setter.
It lost because a caller that forces colour already asks for escapes, and the setter adds an option for a rare split.

### 5. The `document` tier takes ctl-text

`document::Text::link` takes a `Link`, so `document` depends on `ctl-text`.
The `Link` and `LinkError` types are re-exported from `ctl_core::document`.
Alternative: store an unvalidated string and validate at render.
It lost because render cannot fail, and a silent drop of a bad link is banned.

## Automatic behaviours

| Behaviour | Override | Disable |
|:--|:--|:--|
| Links on a terminal on the allow-list | `FORCE_HYPERLINK=1` for a terminal off it | `FORCE_HYPERLINK=0` or `false`; colour off |
| `Document::render` writes links under `Always` | `ColorMode` | `ColorMode::Never` or `Auto` |
| The encoder writes links | `Encoder::hyperlinks(Hyperlinks::On)` | `Hyperlinks::Off`, the default |

## Risks / Trade-offs

1. **`tmux` and `screen` swallow OSC 8** → neither is on the list, so a user sets `FORCE_HYPERLINK=1` after configuring them.
2. **The `document` tier grows** → the `check:size` budgets rise by the measured amount, stated in the pull request.
3. **A terminal on the list lacks links in an old version** → `FORCE_HYPERLINK=0`.

[engine]: ../archive/2026-11-10-terminal-render-engine/design.md
[rex]: https://www.superlogical.com/rex/docs/reference/mac-settings#links
[ghostty]: https://ghostty.org/docs/vt/osc/8
[osc8]: https://gist.github.com/egmontkob/eb114294efbcd5adb1944c9f3cb5feda/5965d6de1b609d8be0ff57b5ad9d4fe172500cf7
