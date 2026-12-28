---
"ctl-core": patch!
---

Keep `normalize_host` and `redact_userinfo` in their single canonical home (`ctl_text` / `ctl_core::text`) by removing the redundant re-exports from `ctl-forge::hosts` and `ctl-git::remote`.
