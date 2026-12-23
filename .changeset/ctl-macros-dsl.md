---
ctl-core: patch!
---

Add the zero-`syn` error-recovering `ctl-macros` proc-macro crate (`skill!`, `topic!`, `doc!`, `text!`) with `rust-analyzer` completion probes, `IntoSpans` single-or-collection trait dispatch, hard line breaks (`Role::LineBreak` / `br;`), compile-time auto-dedenting `code_block`, `bon` typestate builders on `SkillDoc` and `SkillTopic`, and `const fn` static validators.
