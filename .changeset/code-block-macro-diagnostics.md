---
"ctl-core": patch
---

Emit dedicated compile-time diagnostics in `ctl-macros` when `code_block` or `verbatim` receives an empty body or multiple adjacent/comma-separated string literals, pointing authors to single auto-dedented multiline raw string literals.
