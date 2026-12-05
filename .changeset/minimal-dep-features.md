---
ctl-core: patch
---

Disable default features on `minijinja` (keeping `builtins`, `macros`, `multi_template`, and `serde`, with `deserialization` gated behind `served`) and tighten explicit `default-features = false` plus patch updates across workspace dependencies.
