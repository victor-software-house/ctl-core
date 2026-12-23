# Tasks: Shared `ctl-git` and `ctl-forge` leaf crates

Queue row: [CTC-096][tasks].
Compile, format, lint, codegen, and test commands run on the build host.

## 1. Codegen spike and standalone `codegen/` workspace

- [x] 1.1 Create excluded standalone workspace `codegen/` (`publish = false`, `CARGO_TARGET_DIR = "target/codegen"`) using `progeny` (`0.3.0`), `askama`, `syn`, `quote`, and `prettyplease`, vendoring GitHub's `descriptions-next/api.github.com/api.github.com.2026-03-10.json` and `schema.docs.graphql` under `crates/forge/openapi/` and `crates/forge/graphql/` (`exclude = ["openapi/"]` in `crates/forge/Cargo.toml`).
  Verify: `mise run codegen` succeeds on GitHub `2026-03-10` for tags `git`, `repos`, `pulls`, `issues`, `actions`, `checks`, `orgs`, `users`, emits `#[cfg(feature = "github-<tag>")]` gates, and `mise run codegen --check` exits 0 on a clean tree and non-zero when a generated file is modified.
  Evidence: `mise run codegen:check` verified 707 operations across 8 tags into 32 generated files with zero diff (`0 written, check_only=true`) and `cargo clippy --locked --manifest-path codegen/Cargo.toml -- -D warnings` passed.
- [x] 1.2 Validate `cargo package --list` tarball size (<10 MB) and `cargo deny check` (adding `"MPL-2.0"` for `cynic` and checking whether `thiserror@1` requires a scoped skip in [deny.toml][deny-toml]).
  Verify: `cargo package -p ctl-forge --allow-dirty` and `mise run deny` pass on the build host.
  Evidence: `cargo package --locked -p ctl-forge` packed 46 files (865.6 KiB compressed, under 10 MB) and passed verify build; `cargo deny --locked check licenses bans sources` passed (`bans ok, licenses ok, sources ok`).

## 2. `ctl-git` leaf crate (`crates/git/`)

- [x] 2.1 Scaffold `crates/git/` (`ctl-git`) with base `git` (`gix` helpers, `RemoteRepo`, `parse_remote`, `parse_slug`, `redact_userinfo`) and opt-in `push` (`gix` + `flate2` + `reqwest::blocking` with `redirect::Policy::none()`), wired into [Cargo.toml][cargo-toml], `crates/core/Cargo.toml` (`git`, `git-push`), and `.config/ver.yaml`.
  Verify: `cargo check --locked -p ctl-core --no-default-features --features app` keeps `gix` and `reqwest` out of `cargo tree`, and `cargo check --locked -p ctl-core --features git,git-push` passes.
  Evidence: `mise run check:tree` and `mise run check:features` passed; `cargo package --locked -p ctl-git` packed 10 files (34.8 KiB compressed) and passed verify build.
- [x] 2.2 Port [verctl-git/src/push.rs][verctl-push] and [pack.rs][verctl-pack] into `ctl-git` with generic `HttpAuth`, typed `Lease` (`Unconditional`, `ExpectAbsent`, `ExpectOid`), `PushError::RemoteAdvanced`, and secret redaction across every HTTP, pkt-line, and sideband error path.
  Verify: `wiremock` integration tests prove all three `Lease` modes, abort-before-POST on mismatch, token redaction on HTTP 401 and band-3 errors, and valid PACK v2 encoding.
  Evidence: All `ctl-git` unit and `wiremock` integration tests in `crates/git/tests/it/main.rs` passed under `mise run test`.

## 3. `ctl-forge` leaf crate (`crates/forge/`)

- [x] 3.1 Implement provider-agnostic core in `crates/forge/`: `AllowedHosts`, `Token` (redacted `Debug`), `SensitiveHeader`, `TokenResolver` (explicit -> env -> `shell-words` command, zero `gh`/`fnox`/1Password/keychain coupling), `AuthError::MissingToken` pre-filled URL builder, redirect-free `reqwest::Client` builder, retry/rate-limit helper, and opt-in `blocking` bridge.
  Verify: unit and `wiremock` tests cover precedence, empty env vars, direct command exec, host allowlist rejection before token lookup, missing-token URL encoding, and redirect blocking.
  Evidence: Unit tests in `crates/forge/src/` and `wiremock` integration tests in `crates/forge/tests/it/main.rs` passed under `mise run test`.
- [x] 3.2 Wire `progeny`-generated GitHub `2026-03-10` REST modules behind `github-{git,repos,pulls,issues,actions,checks,orgs,users}` plus `X-GitHub-Api-Version: 2026-03-10` default header, GitHub Smart HTTP credential helper (`x-access-token`), and high-level helpers (`commit_exists`, `create_ref`, `set_default_branch`, `find_open_pr`, `create_pr`, `update_pr`, `get_pr_head`).
  Verify: `wiremock` tests prove each high-level helper, same-repo PR filtering, custom `GITHUB_API_URL` / enterprise host `/api/v3` routing, and feature-isolation builds (`--no-default-features --features github-git,github-repos,github-pulls`).
  Evidence: `wiremock` REST tests, `mise run check:features`, and `mise run check:tree` all passed.
- [x] 3.3 Wire `cynic`-checked GitHub GraphQL support behind `github-graphql` (`forge-github-graphql`) against `crates/forge/graphql/schema.docs.graphql` registered in `crates/forge/build.rs`.
  Verify: `wiremock` tests prove authenticated GraphQL execution and token redaction when `github-graphql` is enabled, and `cargo tree` excludes `cynic` when disabled.
  Evidence: `cynic` GraphQL `wiremock` tests passed and `mise run check:tree` proved `cynic` stays absent when `forge-github-graphql` is off.

## 4. Freshness workflow, docs, size budgets, and verification

- [x] 4.1 Add `.github/workflows/forge-schema-freshness.yml` (weekly check on `api.github.com.2026-03-10.json` and `schema.docs.graphql`, additive PR / breaking issue), update [AGENTS.md][agents], crate READMEs, rustdoc, `check:features`, `[workspace.metadata.size.tiers]` (`git-push` and `forge-github`), and add a `.changeset/` fragment.
  Verify: `mise run verify`, `mise run codegen --check`, `mise run check:features`, `mise run check:size`, `mise run check:repo`, and `openspec validate git-and-forge-crates --strict` all pass.
  Evidence: `format`, `deny`, `deps`, `lint`, `test`, `verify:doc`, `check:tree`, `check:features`, `check:size` (`git-push` 620,164 B, `forge-github` 2,028,334 B), and `check:repo` all passed.

[tasks]: ../../../tasks.yaml
[agents]: ../../../AGENTS.md
[cargo-toml]: ../../../Cargo.toml
[deny-toml]: ../../../deny.toml
[verctl-push]: https://github.com/victor-software-house/verctl/blob/3962f0d5/crates/git/src/push.rs
[verctl-pack]: https://github.com/victor-software-house/verctl/blob/3962f0d5/crates/git/src/push/pack.rs
