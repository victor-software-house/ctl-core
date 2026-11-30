---
ctl-core: patch
---

A span can point to a link, and the pretty output writes it as an OSC 8 hyperlink where the terminal shows one.
`document::Text::link(role, value, link)` adds a linked span, and `Text::file_link(role, value, path)` builds a `file://` link from an absolute path.
`document::Link` and `LinkError` are `ctl-text`'s types, and `document::Span::link` reads a span's link.
JSON, TSV, CSV, and Markdown print the text alone.

A stream shows links only where it writes colour.
Then `FORCE_HYPERLINK` set, non-empty, and not `0` or `false` turns them on, and `0` or `false` turns them off.
Otherwise a terminal on the allow-list shows them: `TERM_PROGRAM` of `iTerm.app`, `WezTerm`, `vscode`, `ghostty`, or `rex`; `TERM` of `xterm-kitty`, `xterm-ghostty`, or `xterm-rex`; `VTE_VERSION` of 5000 or more; or `WT_SESSION` set.
`Document::render` writes links under `ColorMode::Always` and none otherwise.

`ctl-text` adds `Link`, `LinkError`, `MAX_LINK_LEN`, `Span::linked`, `Span::link`, `Text::linked`, and `Text::push_linked`.
A link is at most 2083 bytes of printable ASCII, and wrapping or cutting keeps it on every fragment.
`ctl-term` adds `Terminal::hyperlinks`, `Hyperlinks`, and `Encoder::hyperlinks`.
The `document` feature now depends on `ctl-text`.
