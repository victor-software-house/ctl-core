# Proposal

## Motivation

CLIs built on `ctl-core` such as `ver init` need interactive terminal onboarding prompts and multi-step forms that share the workspace's theme, cell-width layout engine, `Document` blocks, and escape-sequence invariants without pulling banned crates (`crossterm`, `console`, `cliclack`) or bloating non-interactive binaries.
Building ad-hoc prompt code inside individual CLIs fragments visual identity, duplicates ANSI handling outside `ctl-term`, and skips shared live-region plumbing needed for future progress and spinner work.

This change introduces modular, feature-gated live-region, raw-input, and interactive prompt primitives across `ctl-layout`, `ctl-term`, and `ctl-core`.

## Changes

1. Add a pure, zero-ANSI rail container widget (`NoteBox`) to `ctl-layout` so any `Renderable` (including rendered `ctl_core::Document` blocks such as `Fields`, `Table`, and `Notice`) sits cleanly inside a rounded rail card with Unicode and ASCII box characters.
2. Add two opt-in features to `ctl-term` (`live` with zero extra dependencies for cursor-managed redraws through `Encoder`, and `raw-input` using already-locked `rustix` `termios` + `event` + `stdio` with zero `unsafe` code for RAII raw mode and key decoding).
3. Add granular, opt-in prompt features to `ctl-core` (`live`, `prompt-core`, `prompt-select`, `prompt-input`, `prompt-form`, and umbrella `prompt`) providing customizable `PromptTheme`, `PromptGlyphs` (defaulting to the workspace's refined rail palette and pre-approved status symbols), `PromptOptions`, `PromptSession`, extensible `Widget`, built-in prompts (`Select`, `MultiSelect`, `Confirm`, `Input`, `Password`), and declarative `Form` workflows with conditional steps and back-navigation.

## Capabilities

### New Capabilities

- `interactive-prompts`: modular, feature-gated live terminal regions, safe Unix raw keyboard decoding, rail note cards, customizable interactive widgets, and declarative multi-step forms.

## Impact

1. Code: additive modules in `ctl-layout`, `ctl-term`, and `ctl-core` with zero `unsafe` code and zero new crates in `Cargo.lock`.
2. Binary size: every prompt and live-region capability sits behind opt-in Cargo features so existing `.text` budgets (`cli`, `help`, `view`, `app`, `usage`, `input*`, `describe`, `skill`, `mcp`, `mcp-unixd`) stay completely unchanged when off.
3. Consumers: `verctl` adopts `ctl-core`'s `prompt` feature directly for `ver init`, deleting its local prompt implementation.
