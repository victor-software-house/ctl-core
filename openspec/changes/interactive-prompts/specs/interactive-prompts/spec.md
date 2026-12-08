# Interactive terminal prompts and live regions

## Purpose

Define modular, feature-gated live terminal redraws, safe Unix raw keyboard decoding, rail note cards, customizable prompt widgets, and declarative multi-step forms across `ctl-layout`, `ctl-term`, and `ctl-core`.

## ADDED Requirements

### Requirement: Pure rail note container in ctl-layout

`ctl-layout` SHALL provide a `NoteBox` widget implementing `Renderable` that frames any child `Renderable` inside a titled rail card obeying `Context::width()` and `Context::box_chars()` without emitting ANSI escape sequences.

#### Scenario: NoteBox wraps a Record in Unicode and ASCII modes

- **WHEN** a caller renders a `NoteBox` around a `Record` at width 40 under `BoxChars::Unicode` and `BoxChars::Ascii`
- **THEN** every rendered line fits within 40 cells, contains zero ESC bytes, and uses rounded rail connectors in Unicode mode and `+`, `-`, `|` in ASCII mode

### Requirement: Opt-in live regions and safe raw input in ctl-term

`ctl-term` SHALL keep `live` and `raw-input` opt-in features outside `default`, emit all cursor control escapes exclusively through `LiveRegion`, and implement Unix raw mode and key decoding without `unsafe` code.

#### Scenario: LiveRegion redraws in place and restores cursor visibility

- **WHEN** a caller renders two frames through `LiveRegion` with colour enabled and finishes the region
- **THEN** the second frame rewinds the previous line count before redrawing, clears trailing lines, and emits cursor-show on finish

#### Scenario: KeyReader decodes CSI arrows, Shift+Tab, UTF-8, and standalone Escape

- **WHEN** a caller feeds `ESC [ A`, `ESC [ Z`, multi-byte UTF-8 text, and a lone `ESC` byte into `KeyReader`
- **THEN** it yields `Key::Up`, `Key::BackTab`, the decoded `Key::Char` values, and `Key::Escape` in order

### Requirement: Modular feature-gated prompt widgets and forms in ctl-core

`ctl-core` SHALL expose `live`, `prompt-core`, `prompt-select`, `prompt-input`, `prompt-form`, and umbrella `prompt` features so consumers compile only the prompt capabilities they use while keeping non-prompt feature tiers at zero binary size growth.

#### Scenario: PromptSession embeds a Document and completes interactive prompts

- **WHEN** a caller runs `intro`, `document`, `Select`, `MultiSelect`, `Confirm`, `Input`, `Password`, and `outro` over a scripted `PromptSession::with_io`
- **THEN** `Document` blocks render through the active `Theme` inside a `NoteBox`, invalid `Input` displays a `!` warning without exiting, and committed answers render with `✔`

#### Scenario: Form supports conditional steps and BackTab navigation

- **WHEN** a `Form` defines a conditional step via `.when(...)` and the user presses `Shift+Tab` on a later step
- **THEN** skipped steps are bypassed in both forward and backward navigation and the previous active step re-opens with its prior state

#### Scenario: Non-interactive terminal returns PromptError::NotInteractive

- **WHEN** a caller constructs `PromptSession::stderr` when standard input or standard error is not attached to a terminal
- **THEN** it fails immediately with `PromptError::NotInteractive` without mutating terminal state
