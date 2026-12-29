---
"ctl-core": patch!
---

Add `@match` control flow, `#(expr)` reading-order `Display` interpolation with coalesced role spans, and `#[derive(ctl_core::Diagnostic)]` (with `DiagnosticResultExt` and `thiserror::Error` integration) across `ctl-macros` and `ctl-core`; rewrite `diagnostic::markdown` and `diagnostic::bridge` with declarative `doc!` and `text!` DSLs; and box `DiagnosticError`'s inner `Diagnostic` behind `diagnostic()`, `into_diagnostic()`, `AsRef`, and `Deref` (replacing the public `.0` field) so `Result<T, DiagnosticError>` stays pointer-sized.
