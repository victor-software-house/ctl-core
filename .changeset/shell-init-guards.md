---
ctl-core: patch
---

`shell_init::Hook` can now invoke flags or multiple plain arguments and guard execution on multiple environment conditions.
`Hook::command(bin, args)` and `Hook::arg(arg)` accept plain words including flags such as `--startup`.
`Hook::require_set(variable)`, `Hook::require_equals(variable, expected)`, and `Hook::require_unset(variable)` compose environment guards evaluated in order before checking `PATH`.
`HookError` gains `Arg` and `Expected` variants; `Hook::new(bin, subcommand, variable)` and its rendered scripts remain unchanged.
