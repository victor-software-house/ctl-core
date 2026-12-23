# Tasks: Shared GitHub REST and Smart HTTP push crate (`ctl-github`)

Queue row: [CTC-096][tasks].
Compile, format, lint, and test commands run on the build host.

## 1. Crate scaffold and feature wiring

- [ ] 1.1 Add workspace member `crates/github` (`ctl-github`) to [Cargo.toml][cargo-toml], wire optional feature `github` in `crates/core/Cargo.toml`, update `.config/ver.yaml` internal pins, and add `crates/github/README.md` and `crates/github/AGENTS.md`.
  Verify: `mise run check:features` and `mise run check:tree` pass with no new dependencies in `app`, `input`, or `mcp` tiers.
- [ ] 1.2 Add a `github` tier to `[workspace.metadata.size.tiers]` and `examples/size` once measured on Linux x86-64.
  Verify: `mise run check:size` passes for every tier.

## 2. Auth and remote parsing

- [ ] 2.1 Implement `Token` (redacted `Debug`), `TokenResolver` (explicit, `GITHUB_TOKEN`, `GH_TOKEN`, optional `shell-words` command), and `AuthError::MissingToken` with pre-filled GitHub classic token URL generation.
  Verify: unit tests cover precedence, empty-var handling, command execution, non-zero command failures, and URL encoding with zero leaks.
- [ ] 2.2 Implement `Repo`, `parse_remote`, `parse_slug`, `api_base_url`, and `redact_userinfo` covering `https://`, `http://`, `ssh://`, and scp-style remotes.
  Verify: unit tests cover ports, trailing `.git`, credentials in userinfo, enterprise hosts, and rejected local paths.

## 3. Blocking REST client

- [ ] 3.1 Implement `GitHubClient` on `reqwest::blocking` with `commit_exists`, `create_ref`, `set_default_branch`, `find_open_pr`, `create_pr`, `update_pr`, and `get_pr_head`.
  Verify: `wiremock` tests cover every endpoint, custom enterprise base URLs, fork PR filtering, HTTP 401/403/404/422 errors, and token redaction.

## 4. Exact-lease Smart HTTP push

- [ ] 4.1 Port `verctl`'s [`push.rs`][verctl-push] and pack encoder into `ctl-github::push`, adding `Lease` (`Unconditional`, `ExpectAbsent`, `ExpectOid`) and `PushError::RemoteAdvanced`.
  Verify: `wiremock` tests cover ref discovery, `ExpectAbsent`, `ExpectOid` match and mismatch (asserting zero `POST` on mismatch), `Unconditional`, side-band channels, `ng` rejection, and token redaction.

## 5. Verification and release prep

- [ ] 5.1 Run full workspace verification, rustdoc checks, and OpenSpec checks, and add a `.changeset/` fragment.
  Verify: `mise run verify`, `mise run check:repo`, and `openspec validate github-smart-http-push --strict` pass.

[tasks]: ../../../tasks.yaml
[cargo-toml]: ../../../Cargo.toml
[verctl-push]: https://github.com/victor-software-house/verctl/blob/a30614bd4f9f638ffec9fb9257be40290a3b6139/crates/git/src/push.rs
