---
ctl-core: patch!
---

Add `App::command_metas` for batch command metadata registration, structured `CommandExample` rich `Text` summaries (`ExamplesLayout::{Auto, Table, Sections, Script}` with `--help` projection via `HelpExamples` and rich inline `{ ... }` + `code_block` support in `skill!`), deterministic column-aligned GFM Markdown tables (`MarkdownOptions::aligned_tables`, `MARKDOWN_ALIGNED`, `Document::to_markdown_with`, and `align_tables;` in `skill!`), composable CLI surface crawling and snapshot testing (`SurfaceCrawl`, `App::surface_cases`, `SurfaceRunner::builder()`, `assert_surface_snapshots!`, and `surface_snapshot_tests!` in `ctl-fixture`), and fix a multi-line `nishiki` token buffer carry-over bug in `highlight`.
