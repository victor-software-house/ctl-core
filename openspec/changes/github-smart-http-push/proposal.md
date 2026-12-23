# Proposal: Shared GitHub REST and Smart HTTP push crate (`ctl-github`)

Queue row: [CTC-096][tasks].

## Motivation

Two ctl CLIs need direct GitHub repository access without shelling out to `gh` or `git push`.
[verctl][verctl-repo] already carries a pure-Rust Git Smart HTTP v1 `git-receive-pack` client ([`verctl-git/src/push.rs`][verctl-push]) and remote parser ([`verctl-core/src/repo.rs`][verctl-repo-rs]), plus its own `GITHUB_TOKEN`/`GH_TOKEN` lookup ([`verctl-core/src/runtime/env.rs`][verctl-env]).
[forkctl][forkctl-repo] currently shells out to `gh` for proposal pull requests ([`src/app/publish.rs`][forkctl-publish]) and to `git push` when bootstrapping a missing downstream branch ([`src/app/init.rs`][forkctl-init]) or pushing a proposal branch.
Shelling out to `git push` trips operator pre-push hooks meant for human branch pushes, and shelling out to `gh` couples `forkctl` to an external CLI binary.
Under the workspace sharing rule in [AGENTS.md][agents], shared behaviour belongs once in `ctl-core` as an optional leaf crate rather than duplicated across CLIs.

## Changes

1. Add a new workspace leaf crate `ctl-github` at `crates/github/`, re-exported behind a new opt-in `github` feature on `ctl-core` (disabled by default so `cli`, `app`, `input`, and `mcp` size tiers stay unchanged).
2. Provide synchronous token resolution (`auth`) supporting explicit token, `GITHUB_TOKEN`, `GH_TOKEN`, and an optional user-configured command, with zero coupling to external secret managers and no OS keychain storage yet.
3. Provide a missing-token error builder that formats a pre-filled GitHub token creation URL naming the exact scopes required by the caller.
4. Provide GitHub remote URL parsing (`Repo`, `parse_remote`, `parse_slug`, `redact_userinfo`) covering `https://`, `http://`, `ssh://`, and scp-style remotes with port stripping and credential redaction.
5. Provide a lightweight blocking REST client (`rest`) built on `reqwest::blocking` and `serde` (no `tokio` or `octocrab`) for commit lookup, ref creation, default-branch updates, and pull request lookup, creation, update, and head inspection.
6. Provide a pure-Rust Git Smart HTTP v1 `git-receive-pack` push client (`push`, extracted from `verctl`) built on `gix` and `reqwest::blocking` with explicit `Lease` modes (`Unconditional`, `ExpectAbsent`, `ExpectOid`), atomic server-side CAS, typed `RemoteAdvanced` errors, and token redaction in every error path.

## Capabilities

### New Capabilities

- `github-transport`: Shared GitHub token resolution, URL parsing, blocking REST operations for refs and pull requests, and exact-lease Smart HTTP v1 `git-receive-pack` push behind `ctl-core`'s optional `github` feature.

### Modified Capabilities

None. Existing `ctl-core` feature tiers remain unchanged when `github` is disabled.

## Impact

- Adds `crates/github` (`ctl-github`) to the root [Cargo.toml][cargo-toml] workspace and `.config/ver.yaml` internal pins, gated behind `github` on `ctl-core`.
- Adds a `github` size tier entry to `[workspace.metadata.size.tiers]` and exercises `github` in `check:features`; zero change to existing tiers.
- Unblocks [forkctl][forkctl-repo] to drop `gh` and local `git push` from `init` and `publish --propose`, and lets [verctl][verctl-repo] retire its duplicate `push.rs` and `repo.rs` copies on adoption.

[tasks]: ../../../tasks.yaml
[agents]: ../../../AGENTS.md
[cargo-toml]: ../../../Cargo.toml
[verctl-repo]: https://github.com/victor-software-house/verctl/tree/a30614bd4f9f638ffec9fb9257be40290a3b6139
[verctl-push]: https://github.com/victor-software-house/verctl/blob/a30614bd4f9f638ffec9fb9257be40290a3b6139/crates/git/src/push.rs
[verctl-repo-rs]: https://github.com/victor-software-house/verctl/blob/a30614bd4f9f638ffec9fb9257be40290a3b6139/crates/core/src/repo.rs
[verctl-env]: https://github.com/victor-software-house/verctl/blob/a30614bd4f9f638ffec9fb9257be40290a3b6139/crates/core/src/runtime/env.rs
[forkctl-repo]: https://github.com/victor-software-house/forkctl/tree/9876fbc48ec6c9ac724b3b826fdd0958b579e25f
[forkctl-publish]: https://github.com/victor-software-house/forkctl/blob/9876fbc48ec6c9ac724b3b826fdd0958b579e25f/src/app/publish.rs
[forkctl-init]: https://github.com/victor-software-house/forkctl/blob/9876fbc48ec6c9ac724b3b826fdd0958b579e25f/src/app/init.rs
