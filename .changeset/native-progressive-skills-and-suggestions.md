---
ctl-core: patch!
ctl-fixture: minor
---

Replace `SkillProse` and `App::with_skill_prose` with type-safe progressive three-tier skills (`SkillDoc`, `SkillTopic`, `SkillBudget`, `--stub`, `--frontmatter`, `--full`, `--topics`, `<topic>`, and `verify_skill` / `verify_skill_stub`), add dedicated configurable `AgentHelp` footers separate from `Examples`, add zero-subprocess agent environment detection with exit-2 targeted error help (`ctl_core::agent`, `AgentMode`), wire zero-dependency typo similarity suggestions globally across parse and built-in verb errors without `clap/suggestions`, and scrub agent environment variables in `ctl_fixture::scrub_env`.
