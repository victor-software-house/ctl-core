---
"ctl-core": patch!
---

Move `normalize_host` and `redact_userinfo` into zero-dependency `ctl-text` and re-export them from `ctl-forge::hosts` and `ctl-git::remote` via `#[doc(inline)] pub use` (source-compatible for callers; marked `patch!` because `rustdoc` JSON does not inline cross-crate re-exports for `cargo-semver-checks`).
