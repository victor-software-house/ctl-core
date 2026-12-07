# Tasks

Compile, format, lint, and test steps run on a Linux build host, given a copy of the tree.

- [ ] 1. Plan: this change, validated, with the ledger row [CTC-068][ledger] pointing at it.
  Proof: `openspec validate --all --strict` and `mise run q check` pass.
- [ ] 2. Add `PowerShell` and `Elvish` to `Shell`, with their completers, scripts, and the `pwsh` alias.
  Proof: `completion.rs` tests for the value parser, the `COMPLETE` request, and the two script snapshots pass.
- [ ] 3. Add `InitShell` and move `InitArgs` and `Hook::script` onto it.
  Proof: `shell_init.rs` tests pass, and `init powershell` and `init pwsh` fail with `InvalidValue`.
- [ ] 4. Check each new script in its real shell, and pin both shells in the test profile.
  Proof: the PowerShell and elvish script tests pass on linux-x64, and fail naming the tool when it is not on `PATH`.
- [ ] 5. Move the docs, the size budgets if they grow, and add the changeset.
  Proof: `check:docs`, `doc`, `check:size`, and `lint:prose` pass.
- [ ] 6. Verify the pull request's CI passes.

[ledger]: ../../../../tasks.yaml
