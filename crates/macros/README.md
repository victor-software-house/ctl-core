# ctl-macros

Zero-`syn`, error-recovering compile-time DSL proc-macros (`skill!`, `topic!`, `doc!`, `text!`) for [`ctl-core`](https://crates.io/crates/ctl-core).

## What it provides

- `text! { ... }`: builds `ctl_core::document::Text` in natural reading order with `IntoSpans` trait dispatch (`code("pm.lock")`, `code(["-c", "-d"])`, `code(["-p", "-P"], "/")`), nested role blocks, static-validated `link(...)`, hard line breaks (`br;`), `@if`, `@for`, and `(expr)` splices.
- `doc! { ... }`: builds `ctl_core::document::Document` trees with compile-time table arity checks, compile-time auto-dedenting `code_block("lang") { ... }` (plus `code_block(verbatim "lang") { ... }`), sections, lists, fields, notices, and rules.
- `skill! { ... }` and `topic! { ... }`: build `ctl_core::catalog::skill::{SkillDoc, SkillTopic}` via `bok` typestate builders with compile-time required fields, `agentskills.io` frontmatter validation, duplicate topic slug/alias detection, and zero runtime binary overhead.
- Error-recovering token parsing with dead-code completion probes anchored to each token's `Span` so `rust-analyzer` offers live autocomplete, hover docs, and go-to-definition inside every macro block.

## Example

Use the macros through `ctl-core` with its `document` or `skill` feature enabled rather than depending on `ctl-macros` directly:

```rust,ignore
use ctl_core::prelude::*;

let guide = skill! {
    description: "Manage repository assets deterministically.",
    license: "MIT",
    section("Rules") {
        ul {
            li { "Commit " code(["pm.toml", "pm.lock"]) " together." }
        }
    }
    commands_slot;
};
```

## Features

This crate has no optional features and stays zero-`syn`, depending only on `litrs`, `proc-macro2`, `quote`, and `unindent`.

## Documentation

API documentation lives on [docs.rs/ctl-macros](https://docs.rs/ctl-macros).

## License

MIT
