---
"ctl-core": patch
---

Upgrade `bok` to `0.0.4`, replace twin `AsciiGlyphs` struct with multi-preset `#[derive(bok::Defaults)]`, and replace repeated `skip` attributes with scoped `only(...)`/`except(...)` field selection and per-field `with(const)`.
