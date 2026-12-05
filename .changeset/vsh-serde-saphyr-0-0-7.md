---
ctl-core: patch
---

Upgrade `vsh-serde-saphyr` to `0.0.7` (rebased on upstream `2.2.0` with optional `snippets` and `encoding` features, `num-traits` removed, and `3.0.0-rc.2` bugfix backports).

Enabling `input-yaml` no longer pulls `annotate-snippets`, `unicode-width/cjk`, `encoding_rs_io`, `encoding_rs`, `num-traits`, or `autocfg` into CLI binaries.
