# Tasks

- [x] Author OpenSpec change `interactive-prompts` and validate with `openspec validate`.
- [x] Add `rustix` workspace dependency entry in root `Cargo.toml` reusing locked `1.1.6`.
- [x] Implement pure zero-ANSI `NoteBox` rail widget and tests in `ctl-layout`.
- [x] Implement opt-in `live` (`LiveRegion`) and `raw-input` (`RawGuard`, `RawStdin`, `Key`, `KeyReader`) features and tests in `ctl-term`.
- [x] Implement modular feature-gated prompt system (`live`, `prompt-core`, `prompt-select`, `prompt-input`, `prompt-form`, `prompt`) in `ctl-core` with `PromptTheme`, `PromptGlyphs`, `PromptOptions`, `PromptError`, `PromptSession`, `Widget`, `Select`, `MultiSelect`, `Confirm`, `Input`, `Password`, and `Form`.
- [x] Add unit, scripted stream, ANSI/plain snapshot, and real PTY (`pty-process`) tests across `ctl-layout`, `ctl-term`, and `ctl-core`.
- [x] Update `mise-tasks/check/features.sh`, crate docs, READMEs, `AGENTS.md`, and `.changeset/` fragment.
- [x] Verify all CI checks, coverage, feature matrix, size budgets, and visual previews before merging.
  - 2026-12-08 UTC: Shipped in [PR 431][ctl-core#431] (followed by changeset fix [PR 434][ctl-core#434] and live-redraw hardening in [PR 439][ctl-core#439]); verified green across CI, feature matrix, coverage, and size budgets.

[ctl-core#431]: https://github.com/victor-software-house/ctl-core/pull/431
[ctl-core#434]: https://github.com/victor-software-house/ctl-core/pull/434
[ctl-core#439]: https://github.com/victor-software-house/ctl-core/pull/439
