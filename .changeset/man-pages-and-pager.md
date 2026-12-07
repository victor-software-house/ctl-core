---
"ctl-core": "patch"
---

Add the opt-in `man` feature to render roff `man(1)` pages from `CommandCatalog` with zero extra dependencies and serve `<cli> man [path...]`.
Add `View::show_paged` and TTY `$PAGER` support (default `less -FRX`) for interactive `<cli> skill` and `<cli> describe` output, while piped and machine formats write straight to stdout.
