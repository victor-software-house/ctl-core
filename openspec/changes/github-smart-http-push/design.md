# Design: Shared GitHub REST and Smart HTTP push crate (`ctl-github`)

## Context

`ctl-core` is a virtual Cargo workspace whose leaf crates release at one version and stay opt-in behind features on the `ctl-core` facade ([AGENTS.md][agents]).
Currently `verctl` owns a pure-Rust Smart HTTP v1 `git-receive-pack` client ([`push.rs`][verctl-push]) and GitHub token lookup ([`env.rs`][verctl-env]), while `forkctl` shells out to `gh` and `git push` ([`publish.rs`][forkctl-publish], [`init.rs`][forkctl-init]).
`qctl` and `rawr` do not talk to GitHub and must not pay compile time or binary size for HTTP or Git object crates.

## Decisions

### 1. New leaf crate `ctl-github` behind opt-in feature `github`

Place the shared code in `crates/github/` (`ctl-github`), depending on no other workspace crate, and re-export it from `ctl-core` only when the `github` feature is enabled.

- **Alternative considered:** Put the modules directly inside `crates/core/` behind a feature, or publish a separate repository. Putting `gix` and `reqwest` in `crates/core/` would bloat `ctl-core`'s manifest and blur its CLI-chassis boundary; a separate repository would split versioning and release orchestration from the rest of the ctl library surface.

### 2. Blocking `reqwest` plus `serde` instead of `octocrab` and `tokio`

Implement both the GitHub REST calls (`rest`) and Smart HTTP v1 push (`push`) with `reqwest::blocking` (rustls TLS, default features off) and typed `serde` structs.

- **Alternative considered:** Reuse `verctl-github`'s `octocrab` + `tokio` runtime. `forkctl` is fully synchronous and has no async runtime; pulling `tokio` and `octocrab` solely for six small REST endpoints (get commit, create ref, update default branch, list/create/update/get pull request) adds heavy compile time and binary size. `verctl` can keep `octocrab` for releases/assets while sharing `ctl-github` for auth, remote parsing, PR primitives, and Smart HTTP push.

### 3. Explicit `Lease` on Smart HTTP `git-receive-pack`

Extend `verctl`'s proven [`push.rs`][verctl-push] signature with a typed `Lease`:

- `Lease::Unconditional`: read the advertised ref OID (or null OID when absent) and push against it (matches `verctl` Version PR pushes).
- `Lease::ExpectAbsent`: require the advertised remote ref to be absent; send null OID as `old_oid`.
- `Lease::ExpectOid(ObjectId)`: require the advertised remote ref to equal the given OID; send that OID as `old_oid`.

If the advertised OID disagrees with the lease, return `PushError::RemoteAdvanced { ref_name, expected, actual }` before packing or uploading objects.
Because `git-receive-pack` validates `old_oid` atomically on the server, concurrent races between discovery and upload also fail closed with no force fallback.

- **Alternative considered:** Shelling out to `git push --force-with-lease` with hook-disabling config. That keeps a `git` subprocess dependency, interacts with operator global hooks and SSH config, and differs between local and CI environments.

### 4. Tool-agnostic token resolution without secret-manager coupling or keychain

Resolve tokens in strict order via `TokenResolver`:

1. Explicit token string supplied by the caller (in-memory override).
2. Environment variable `GITHUB_TOKEN`, else `GH_TOKEN` (empty values count as unset).
3. Optional token command supplied by the caller or via `<ENV_PREFIX>_GITHUB_TOKEN_CMD`, parsed with `shell-words` and executed directly without a shell; trimmed first stdout line is the token.

Never read `gh` CLI logins, never hardcode `fnox` or 1Password, and do not add OS keychain storage in this change.
When no token resolves, return `AuthError::MissingToken` carrying a pre-filled GitHub token creation URL (`https://<host>/settings/tokens/new?scopes=<csv>&description=<encoded>`) constructed from the caller's required scopes and description.

- **Alternative considered:** Integrating OS keychain (`keyring`) or calling `gh auth token` automatically. Keychain adds platform-specific native dependencies and signing considerations not yet owned by `ctl-core`; falling back to `gh auth token` reintroduces the `gh` binary dependency and hides which identity is pushing.
- **Override and disable paths:** Callers override automatic env/command lookup by passing an explicit token to `TokenResolver::fixed`, override the API base URL via `GITHUB_API_URL` or `ClientConfig::api_base_url`, and disable command execution by leaving `command` unset or passing `TokenResolver::env_only()`.

### 5. Secret redaction and host allowlist invariants

Mark every `Authorization` header as sensitive (`HeaderValue::set_sensitive(true)`), strip URLs from `reqwest::Error` via `reqwest::Error::without_url`, and scrub the resolved token from every HTTP error body, pkt-line error, and `Debug` implementation (`Token` wraps a private string whose `Debug` prints `<redacted>`).
Reject any remote host other than `github.com` (normalizing `ssh.github.com` to `github.com`) or an explicitly configured enterprise host before resolving tokens or sending HTTP requests, so a crafted or typo-squatted remote URL can never receive `GITHUB_TOKEN`.

## Risks and Trade-offs

- **Smart HTTP packfile size:** `push.rs` encodes a v2 packfile without delta compression, which is ideal for single-commit proposal and base-commit pushes but slower for multi-thousand-commit histories. That matches both `verctl` and `forkctl` workloads.
- **Enterprise hosts:** REST (`api_base_url`) must map `github.com` to `https://api.github.com` and custom hosts `ghe.example.com` to `https://ghe.example.com/api/v3` unless `GITHUB_API_URL` overrides the base URL. Smart HTTP push URLs are always built on the web host as `https://<host>/<owner>/<name>.git` and never use the API base URL.

[agents]: ../../../AGENTS.md
[verctl-push]: https://github.com/victor-software-house/verctl/blob/a30614bd4f9f638ffec9fb9257be40290a3b6139/crates/git/src/push.rs
[verctl-env]: https://github.com/victor-software-house/verctl/blob/a30614bd4f9f638ffec9fb9257be40290a3b6139/crates/core/src/runtime/env.rs
[forkctl-publish]: https://github.com/victor-software-house/forkctl/blob/9876fbc48ec6c9ac724b3b826fdd0958b579e25f/src/app/publish.rs
[forkctl-init]: https://github.com/victor-software-house/forkctl/blob/9876fbc48ec6c9ac724b3b826fdd0958b579e25f/src/app/init.rs
