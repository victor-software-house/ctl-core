---
ctl-core: patch!
---

`completion <SHELL>` takes PowerShell and elvish, beside bash, zsh, and fish.
`Shell` gains `PowerShell`, with the command-line value `powershell` and the alias `pwsh`, and `Elvish`, with the value `elvish`.
Their JSON names are `powershell` and `elvish`.
`Shell::script` writes the registration `clap_complete` writes for each, and `COMPLETE=pwsh`, `COMPLETE=powershell`, and `COMPLETE=elvish` print it.
The `pwsh` alias is the name mise passes.

A user loads each script from a startup file:

| Shell | Startup file | Line |
|:--|:--|:--|
| PowerShell | `$PROFILE` | `toy completion powershell \| Out-String \| Invoke-Expression` |
| elvish | `~/.config/elvish/rc.elv` | `eval (toy completion elvish \| slurp)` |

Nushell is not added, because `clap_complete` has no dynamic completer for it.

Breaking changes:

1. `Shell` is still exhaustive, so a `match` on it needs an arm for each new variant.
2. `init <SHELL>` keeps bash, zsh, and fish, because its hook has no form for PowerShell or elvish.
   `shell_init::InitShell` is the new closed type of those three shells, and `From<InitShell> for Shell` converts it.
   `InitArgs::shell` and `Hook::script` take an `InitShell` where they took a `Shell`.
   `Script::shell` is still a `Shell`.
3. `COMPLETE=<shell>` with an unsupported shell names five shells in its error where it named three.
   The help of `completion` lists `[bash|zsh|fish|powershell|elvish]`.

Migration: pass `InitShell::Fish` where `hook.script(Shell::Fish)` was called, and read `args.shell` of `InitArgs` as an `InitShell`.
Add a `Shell::PowerShell` and a `Shell::Elvish` arm to each `match` on a `Shell`.
