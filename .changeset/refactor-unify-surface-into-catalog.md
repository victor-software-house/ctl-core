---
"ctl-core": "patch!"
---

Unify `Surface` into `CommandCatalog`, exposing `for_cli`, `from_command`, `top_level`, `groups`, `arguments`, `inherited_arguments`, and `require_shorts`.
Drop the unused `served` module, the `surface*` and `served` features, and the `minijinja` dependency.
