# Design

## Layering and modularity

Each concern lives in the workspace crate that owns it, preserving strict downward dependencies (`ctl-layout` and `ctl-term` depend only on `ctl-text`; `ctl-core` composes them):

1. `ctl-layout`: `NoteBox` lays out a titled rail card around any `&dyn Renderable` using `Context::width()` and `Context::box_chars()`, emitting plain `ctl_text::Line`s with zero escape bytes.
2. `ctl-term`:
   - Feature `live` (zero extra dependencies) exposes `LiveRegion`, which wraps `Encoder` to hide/restore the cursor, rewind the previous frame, and clear to end of screen.
     `ctl-term` remains the sole escape-sequence emitter in the workspace.
   - Feature `raw-input` (opt-in, `rustix` with `std`, `termios`, `event`, `stdio`) exposes `RawGuard`, `RawStdin`, `EscapeProbe`, `Key`, and `KeyReader` with zero `unsafe` code and zero new crates in `Cargo.lock`.
     `RawGuard` sets raw mode via `Termios::make_raw()` while preserving `OutputModes::OPOST` so newline translation stays intact across live redraws, and restores the saved `Termios` on drop.
3. `ctl-core`:
   - Feature `live` re-exports `ctl_term::LiveRegion` and `ctl_layout::NoteBox` without pulling raw terminal input.
   - Feature `prompt-core` provides `PromptTheme` (derived from `Theme`), `PromptGlyphs` (`unicode`, `cliclack`, and `ascii` presets plus per-glyph setters), `PromptOptions`, `PromptError` (`Clone + Eq` carrying `io_failure()`), `PromptSession`, and the open `Widget` trait.
   - Feature `prompt-select` adds `Choice`, `Select`, and `MultiSelect` (scrolling viewport, hints, `a` toggle-all, min/max selection bounds).
   - Feature `prompt-input` adds `Confirm`, `Input` (cursor editing, placeholder, default, live validation), and `Password` (masked secret entry with custom mask and validation).
   - Feature `prompt-form` adds declarative `Form` steps with conditional `.when(...)` predicates, step progress indicators, and `Shift+Tab` (`BackTab`) back-navigation.
   - Feature `prompt` enables `prompt-core`, `prompt-select`, `prompt-input`, and `prompt-form`.

## Visual design and pre-approved symbols

The default `PromptGlyphs::unicode()` preset renders a vertical rail with an inverse pill intro badge, rounded rail note boxes embedding real `Document` blocks (`Fields`, `Table`, `Notice`), bold cyan active steps, and the pre-approved status symbols shared across sibling tools (`✔` completed, `✘` cancelled or failed, `!` warning or validation error, `◆` active step, `◇` note header, `●`/`○` radio, `■`/`□` checkbox, `·` hint separator).
`PromptGlyphs::ascii()` and `BoxChars::Ascii` provide a plain ASCII fallback, and every glyph and style role is replaceable through `PromptGlyphs` and `PromptTheme`.

## Non-interactive safety and testing

`PromptSession::stderr` refuses non-interactive sessions cleanly with `PromptError::NotInteractive` whenever stdin or stderr is not a terminal.
`PromptSession::with_io` accepts arbitrary `Read` and `Write` streams plus an explicit `Terminal`, enabling deterministic unit and ANSI/plain verification without spawning a TTY, complemented by real pseudo-terminal integration tests via `pty-process`.
