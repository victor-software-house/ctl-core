---
ctl-core: patch
---

Replace duplicated dedenting, string decoding, and static validators across `ctl-macros`, `ctl-core`, and `ctl-text` with single-source `unindent`, `litrs`, and span-anchored `const` checks, add `else` support to `@if` inside `skill!`, and make `check:features` auto-discover every workspace package and feature from `cargo metadata`.
