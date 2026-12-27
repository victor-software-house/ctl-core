---
"ctl-core": patch
---

Adopt `bok` `0.0.2` and `unixd` `0.1.0-rc.2` across the workspace:

- Upgrade existing `bok` builders across `ctl-forge`, `ctl-core`, and `ctl-fixture` to `0.0.2` (`const`, `default_impl`, collection accumulators, `Getters`, `With`, and `EnumStr`).
- Replace all four internal `#[expect(clippy::too_many_arguments)]` functions with `#[bok::builder]` or `const` `Builder` structs.
- Derive `bok::EnumStr` (`copy`, `trim`) across `ctl-layout` and `ctl-core` style enums, `bok::Defaults` over TOML for `PromptGlyphs`, and `bok::With` / `bok::Getters` across `ctl-core` and `ctl-input`.
