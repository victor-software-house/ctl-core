---
"ctl-core": minor
---

Add `ctl_core::github_actions::OutputWriter` for typed `$GITHUB_OUTPUT` writing (single-line and collision-free multiline heredoc entries) and emit automatic `::error::` workflow annotations on stderr for non-JSON top-level `App` failures when `GITHUB_ACTIONS=true`.
