---
"ctl-core": patch!
---

Add the opt-in `diagnostics` Cargo feature (`ctl_core::diagnostic`, backed by `annotate-snippets`, `bok`, and `thiserror 2`), bounded opt-in source excerpts and byte spans on `ctl_input::InputError`/`Problem`, declarative `src/assets/errors.toml` catalog defaults, secret-field span redaction, and `unixd 0.1.0-rc.3`.
