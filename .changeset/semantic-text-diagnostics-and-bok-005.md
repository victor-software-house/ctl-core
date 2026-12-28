---
"ctl-core": patch!
---

Upgrade `ctl_core::diagnostic::{Diagnostic, LabeledSpan}` to carry semantic `ctl_core::document::Text` spans (sharing the `text!` / `doc!` / `skill!` DSL) across ANSI-styled terminals, plain terminals, GFM Markdown (`Diagnostic::to_document`, `Diagnostic::to_markdown`, `--format markdown`), and ANSI-free JSON `ErrorBody`; expose `Text::to_markdown` and `Document::to_markdown` under the lightweight `document` feature; adopt `bok 0.0.5` (`ColorMode` derives `EnumStr` dropping `ParseColorError`, `Shell` drops the `cli_name` wrapper in favor of `as_str`, and `ServiceMechanism` serializes through `#[bok(serialize)]`); and update to template `v0.0.264`.
