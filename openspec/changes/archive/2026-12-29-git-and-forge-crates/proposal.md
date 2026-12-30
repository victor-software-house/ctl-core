# Proposal: Shared `ctl-git` and `ctl-forge` leaf crates

Queue row: [CTC-096][tasks].
Research record: [research.md][research].

## Motivation

Multiple ctl CLIs need pure-Rust Git transport and typed forge API access without shelling out to `git push` or `gh`, and without hand-maintaining provider REST structs:

1. [verctl][verctl-repo] currently carries a 612-line pure-Rust Smart HTTP v1 `git-receive-pack` + PACK v2 client ([`verctl-git/src/push.rs`][verctl-push]), its own remote URL parser ([`verctl-core/src/runtime/repo.rs`][verctl-repo-rs]), token lookup ([`verctl-core/src/runtime/env.rs`][verctl-env]), and an `octocrab`-based GitHub layer where 21 of 32 call sites already bypass `octocrab`'s typed builders.
2. [forkctl][forkctl-repo] currently shells out to `git push` when bootstrapping missing downstream branches or pushing proposal branches (tripping local pre-push branch-name hooks) and shells out to `gh` in four places.
3. Smart HTTP `git-receive-pack` is standard Git protocol, not GitHub-specific, while GitHub is one forge provider among future peers (GitLab, Gitea/Forgejo).

Under [AGENTS.md][agents], shared behaviour lives once in `ctl-core` as opt-in leaf crates so non-network CLIs (`qctl`, `kiban`, `hakkiri`) pay zero compile time and zero binary bytes.

## Changes

1. Add workspace leaf crate `ctl-git` (`crates/git/`, facade features `git` and `git-push`) providing remote URL parsing/normalization, credential redaction, and provider-agnostic pure-Rust Smart HTTP v1 `git-receive-pack` + PACK v2 push with explicit `Lease` modes (`Unconditional`, `ExpectAbsent`, `ExpectOid`) built on `gix`, `flate2`, and `reqwest::blocking`.
2. Add workspace leaf crate `ctl-forge` (`crates/forge/`, facade features `forge`, `forge-blocking`, `forge-github`, per-domain `forge-github-{git,repos,pulls,issues,actions,checks,orgs,users}`, and `forge-github-graphql`) providing provider-agnostic host allowlisting, `TokenResolver` (env + optional command + pre-filled classic token URL, zero secret-manager or keychain coupling), sensitive header redaction, and retry/rate-limit transport.
3. Generate GitHub REST bindings for GitHub's latest stable API **`2026-03-10`** (`api.github.com.2026-03-10.json`, OpenAPI 3.1) using `progeny` inside an excluded standalone `codegen/` workspace (`askama` templates + `syn`/`quote`/`prettyplease`, matching `nishiki`), slicing complete OpenAPI tag domains behind per-domain Cargo features so consumers compile only enabled domains and fat LTO ships only called endpoints.
4. Add `cynic`-backed GitHub GraphQL support behind `forge-github-graphql` validated at compile time against GitHub's official `schema.docs.graphql` (adding `MPL-2.0` to [deny.toml][deny-toml]; file-level weak copyleft does not affect `ctl-core`'s `MIT` license).
5. Add `mise run codegen` / `codegen --check` and a weekly freshness workflow watching GitHub's `2026-03-10` OpenAPI spec and `schema.docs.graphql`.

## Capabilities

### New Capabilities

- `git-transport`: Provider-agnostic remote URL parsing, credential redaction, and exact-lease pure-Rust Smart HTTP v1 `git-receive-pack` push behind `ctl-core`'s opt-in `git` and `git-push` features.
- `forge-client`: Provider-agnostic forge auth, host allowlist, retry transport, blocking bridge, feature-gated `progeny`-generated GitHub `2026-03-10` REST domains, and `cynic`-checked GitHub GraphQL behind `ctl-core`'s opt-in `forge*` features.

### Modified Capabilities

None. Existing `ctl-core` feature tiers stay byte-identical when `git*` and `forge*` are disabled.

## Impact

- Adds `crates/git` (`ctl-git`) and `crates/forge` (`ctl-forge`) to [Cargo.toml][cargo-toml] and `.config/ver.yaml`, plus excluded `codegen/` (`publish = false`).
- Adds `git-push` and `forge-github` tiers to `[workspace.metadata.size.tiers]` and `check:features`; zero change to existing tiers.
- Unblocks [forkctl][forkctl-repo] (`FRK-047`) to drop `gh` and local `git push`, and lets [verctl][verctl-repo] (`VER-201`) delete its duplicate `push.rs` and drop `octocrab`.

[tasks]: ../../../../tasks.yaml
[research]: research.md
[agents]: ../../../../AGENTS.md
[cargo-toml]: ../../../../Cargo.toml
[deny-toml]: ../../../../deny.toml
[verctl-repo]: https://github.com/victor-software-house/verctl/tree/3962f0d5
[verctl-push]: https://github.com/victor-software-house/verctl/blob/3962f0d5/crates/git/src/push.rs
[verctl-repo-rs]: https://github.com/victor-software-house/verctl/blob/3962f0d5/crates/core/src/runtime/repo.rs
[verctl-env]: https://github.com/victor-software-house/verctl/blob/3962f0d5/crates/core/src/runtime/env.rs
[forkctl-repo]: https://github.com/victor-software-house/forkctl/tree/9876fbc48ec6c9ac724b3b826fdd0958b579e25f
