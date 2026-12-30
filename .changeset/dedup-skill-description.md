---
"ctl-core": patch
---

Stop duplicating YAML frontmatter `description` verbatim into rendered Tier 1 `SKILL.md` stub and Tier 2 `<cli> skill` / `--full` guide bodies; render an intro paragraph in the Tier 1 stub only when `StubConfig::intro` / `stub_intro` is explicitly configured.
