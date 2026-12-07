# Design

## Decisions

1. **Only the two shells with a reference implementation.**
   - `clap_complete` 4.6.11 writes a registration for PowerShell and elvish, and ctl-core already calls the same engine for bash, zsh, and fish.
   - Nushell and xonsh have no dynamic completer there.
   - The alternative was a registration ctl-core writes itself, which [CTC-051][ledger] keeps.
     It lost because it is new shell syntax with no reference to check it against.
2. **`Shell` stays the one set `completion` takes, and `init` takes its own.**
   - The `init` hook has no reference implementation for PowerShell or elvish.
     So `InitShell` holds bash, zsh, and fish, and converts into `Shell` for the `Script` it returns.
   - One alternative was `Shell` for both verbs, with a run-time error for the two new shells in `init`.
     Another was an `Option` from `Hook::script`.
   - Both lost: Clap would accept `init pwsh`, and the hook would match on shells it can never see.
   - With `InitShell`, `init pwsh` is still Clap's invalid-value error, and the compiler shows every place a later shell needs a hook.
3. **`pwsh` is an alias of `powershell`.**
   - mise runs `<bin> completion <shell>` with its own shell name, which is `pwsh` for PowerShell.
   - Clap's `ValueEnum` alias serves the argument and the `COMPLETE` request, so no second parser exists.
   - The alias stays out of the help value list, which names `powershell`.
   - A variant named `PowerShell` alone would give the value `power-shell`, so the value is set by hand.
4. **No lines after the scripts.**
   - The zsh script needs lines because zsh autoloads it from `fpath`.
   - PowerShell and elvish read the script from the startup file, as bash and fish do.
     So each script is the one `clap_complete` writes.
5. **The startup lines follow each shell's own rules.**
   - PowerShell reads `$PROFILE`.
   - Elvish reads `~/.config/elvish/rc.elv`.
   - `clap_complete`'s own documentation names `~/.elvish/rc.elv`, which elvish ignores from 0.21.0.
     The line here follows elvish's documentation.
6. **A real shell reads each script, as for the other shells.**
   - PowerShell parses the file with its own language parser, through `pwsh`.
   - `elvish -compileonly` has no `edit:` namespace outside an interactive session, so it refuses the first line of the script.
     A small elvish file evaluates the script in a namespace with a stub `edit:completion:arg-completer`.
     A parse error, a compile error, or a closure that fails to compile then fails the test.
   - The test starts both shells with an environment that needs no ICU library and sends no telemetry.
7. **How the tools are pinned.**
   - PowerShell is in the mise registry as `powershell`, so `mise.test.toml` pins that name.
   - Elvish is in neither the mise registry nor aqua, so it takes the `conda:` backend that already provides zsh and fish there.
   - The lock is written with the mise version CI installs, for linux-x64 and macos-arm64.

## Overrides

Nothing here is automatic.
`COMPLETE=0` or an empty `COMPLETE` still turns the hook off, as before.

[ledger]: ../../../../tasks.yaml
