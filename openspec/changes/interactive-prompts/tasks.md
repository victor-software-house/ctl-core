# Tasks

- [x] Author OpenSpec change `interactive-prompts` and validate with `openspec validate`.
- [x] Add `rustix` workspace dependency entry in root `Cargo.toml` reusing locked `1.1.6`.
- [x] Implement pure zero-ANSI `NoteBox` rail widget and tests in `ctl-layout`.
- [x] Implement opt-in `live` (`LiveRegion`) and `raw-input` (`RawGuard`, `RawStdin`, `Key`, `KeyReader`) features and tests in `ctl-term`.
- [x] Implement modular feature-gated prompt system (`live`, `prompt-core`, `prompt-select`, `prompt-input`, `prompt-form`, `prompt`) in `ctl-core` with `PromptTheme`, `PromptGlyphs`, `PromptOptions`, `PromptError`, `PromptSession`, `Widget`, `Select`, `MultiSelect`, `Confirm`, `Input`, `Password`, and `Form`.
- [x] Add unit, scripted stream, ANSI/plain snapshot, and real PTY (`pty-process`) tests across `ctl-layout`, `ctl-term`, and `ctl-core`.
- [x] Update `mise-tasks/check/features.sh`, crate docs, READMEs, `AGENTS.md`, and `.changeset/` fragment.
- [ ] Verify all CI checks, coverage, feature matrix, size budgets, and visual previews before merging.
