---
"ctl-core": patch
---

Harden interactive prompts and live terminal regions across real terminal environments: add DEC 2026 synchronised redraws, identical-frame and leading-line diffing, cursor-only movement fast paths, `TerminalGuard` bracketed paste and panic cursor recovery, `ctl_term::window_size` live resize reflow and short-viewport height clamping, exact wide-glyph wrap accounting, macOS `Option`/readline word-editing and bracketed paste decoding, rail-preserving narrow-width wrapping for headers/warnings/hints/summaries/labels, colour-independent `MultiSelect` focus pointers, and distinct default vs placeholder hints on `Input`.
