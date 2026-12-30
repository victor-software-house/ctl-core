# Research: Shared Git transport and generated forge clients

Measured and verified on 2026-12-23 using primary upstream repositories, documentation, and `Cargo.toml` manifests.
This research informs `CTC-096` (`git-and-forge-crates`), `forkctl` `FRK-047`, and `verctl` `VER-201`.

## Summary

1. `gitoxide` (`gix`) still has no `push` or `send-pack` implementation, so `ctl-git` should extract `verctl`'s pure-Rust Smart HTTP v1 `git-receive-pack` and PACK v2 client as a provider-agnostic crate.
2. GitHub's latest stable REST API version is `2026-03-10` (OpenAPI 3.0 and 3.1 in [github/rest-api-description][gh-rest-spec]), not `2022-11-28`.
   GitHub's official GraphQL SDL schema is publicly downloadable without auth at [schema.docs.graphql][gh-gql-schema].
3. For Rust OpenAPI code generation on GitHub's spec, [progeny][progeny-repo] (`0.3.0`, `MIT OR Apache-2.0`) beats [progenitor][progenitor-repo], [ploidy][ploidy-repo], [openapi-to-rust][o2r-repo], and [oas3-gen][oas3-repo].
4. For Rust GraphQL code generation on `schema.docs.graphql`, [cynic][cynic-repo] (`v3.13.2`, `MPL-2.0`) is the actively maintained choice.
   `MPL-2.0` is file-level weak copyleft and does not affect `ctl-core`'s `MIT` license.
5. Code generation should live in an excluded standalone `codegen/` workspace using `progeny`, `askama` `.rs.j2` templates, `syn`, `quote`, and `prettyplease`, matching [nishiki][nishiki-repo], so generator dependencies never unify into `ctl-core` builds or `check:size`.

## 1. Upstream forge schemas

1. **GitHub REST (`2026-03-10`):**
   - Verified in [github/rest-api-description][gh-rest-spec] and [GitHub API Versions][gh-api-versions]: `2026-03-10` shipped on 2026-03-10 as the latest stable REST API date version.
   - `2022-11-28` remains the unversioned default and is in its 24-month support window.
   - Both OpenAPI 3.0 (`descriptions/api.github.com/api.github.com.2026-03-10.json`) and OpenAPI 3.1 (`descriptions-next/api.github.com/api.github.com.2026-03-10.json`) are published in bundled form.
   - Requests pin `X-GitHub-Api-Version: 2026-03-10`.
2. **GitHub GraphQL:**
   - Verified in [GitHub Public Schema][gh-public-schema] and [github/docs][gh-docs-gql]: `schema.docs.graphql` (~1.4 MB) is published directly without authentication and follows a no-breaking-change deprecation policy.
3. **Future forge providers (re-verify before implementation):**
   - **GitLab:** publishes OpenAPI 3.0 YAML at `doc/api/openapi/openapi_v3.yaml` ([GitLab OpenAPI Docs][gitlab-openapi]).
     OpenAPI 2.0 (`openapi_v2.yaml`) is deprecated.
   - **Gitea and Forgejo:** Gitea publishes OpenAPI 3.0.3 and Swagger 2.0 ([Gitea API Docs][gitea-openapi]); Forgejo tracks OpenAPI 3.0 migration alongside Swagger 2.0.
   - **Required re-check rule:** Before planning or implementing any non-GitHub forge provider in `ctl-forge`, re-verify its current upstream OpenAPI URL, latest stable API version, dialect (`3.0`/`3.1`/`2.0`), and generator compatibility rather than relying on this snapshot.

## 2. Why `octocrab` loses to generated `reqwest` clients

Auditing [verctl-github][verctl-github] shows that 21 of 32 API call sites (~66%) already bypass `octocrab`'s typed builders via raw `crab.get(route)`, `crab.post(route)`, `crab.patch(route)`, or `crab.graphql(...)` with hand-written `serde` structs.
`octocrab` is hand-maintained (not OpenAPI-generated), lacks typed builders for endpoints `ctl` CLIs need (`rules/branches`, `auto_merge`, `PATCH /repos/{owner}/{repo}` `default_branch`), decodes large structs with unused fields, and drags in `cargo_metadata`, `snafu`, `jiff`, `arc-swap`, `secrecy`, plus duplicate `base64 0.22` and `getrandom 0.2` versions.

## 3. Rust OpenAPI generator comparison

All five generators below emit async `reqwest` clients, matching the `reqwest 0.13` + `rustls` + `aws-lc-rs` stack shared by `verctl`, `pm`, `lookup`, and `gix`.

| Generator | GitHub spec evidence | Dialects | Feature gating | Runtime dependencies | Verdict |
| :--- | :--- | :--- | :--- | :--- | :--- |
| [progeny][progeny-repo] (`0.3.0`, `MIT OR Apache-2.0`) | Compiles and clippy-denies `github-31` on every PR ([tier.toml][progeny-tier]) plus payload round-trips | 3.0, 3.1, Swagger 2.0 | Library API (`progeny::Config`) enables tag slicing and `#[cfg(feature = "...")]` emission in `codegen/` | Zero wrapper crate (`reqwest 0.13`, `serde`, `serde_json`, optional `jiff` or `String`); hand-written serde (65% less compile CPU, 50% less peak RAM); lenient response decoding | **Selected** |
| [progenitor][progenitor-repo] (`0.17`, used in `lookup`) | [Issue #395][progenitor-395] ("Path to GitHub client") remains open with 7+ unchecked blockers (`typify` title collisions, servers param, no 3.1) | 3.0 only | None built-in | `progenitor-client`, `reqwest 0.13`, `jiff`, `regress` | Rejected for GitHub |
| [ploidy][ploidy-repo] (`Apache-2.0`) | Benchmarked on GitHub (900 types, 1,100 ops, <2s) | 3.0, 3.1 | Native per-resource Cargo features (`x-resource-name`/`x-resourceId`) | `ploidy-util` hard-depends on `chrono`, `base64 0.22` (fails `multiple-versions = "deny"`), `uuid`, `itertools`; header params unsupported; lowest 2xx response only | Rejected on runtime deps and missing header/status support |
| [openapi-to-rust][o2r-repo] (`MIT`) | `github.json` in 56-spec corpus | 3.0, 3.1, exp 3.2 | Compile-time `tag:<Tag>` selection + `prune_models` (no Cargo features) | `reqwest`, `serde`, opt-out `chrono` -> `String` | Backup if `progeny` hits an unexpected blocker |
| [oas3-gen][oas3-repo] (`0.29`, `MIT`) | No GitHub PR gate | 3.1 only | Operation-ID `--only`/`--exclude` only | `oas3-gen-support`, `chrono`, `validator`, `secrecy`, `serde_with`, `indexmap` | Rejected on runtime weight |

Note: once `progeny` is proven in `ctl-core`, [lookup][lookup-repo] can evaluate migrating from `progenitor` to `progeny` in a separate follow-up change.

## 4. Rust GraphQL generator comparison

OpenAPI generators cover REST only; GitHub mutations such as `createCommitOnBranch` and `enablePullRequestAutoMerge` require GraphQL.

| Crate | Maintenance (2026-12) | License | `reqwest 0.13` & sync support | Schema workflow | Verdict |
| :--- | :--- | :--- | :--- | :--- | :--- |
| [cynic][cynic-repo] (`v3.13.2` / `3.14`) | Active on Codeberg (GraphQL 2025 spec, `@oneOf`, `missing_docs` fixes) | `MPL-2.0` | Native `http-reqwest` and `http-reqwest-blocking` on `reqwest 0.13` | `cynic-codegen` registers `schema.docs.graphql` once at build time; queries checked at compile time | **Selected** |
| [graphql-client][gql-client-repo] (`0.16.1`) | Passively maintained as of 2026-12-01 (no new features) | `MIT OR Apache-2.0` | Generic serde payload over any HTTP client | `.graphql` files validated by proc-macro or CLI | Rejected on maintenance status |

### `MPL-2.0` license impact on `ctl-core`

`MPL-2.0` is a **file-level** weak copyleft license (Section 3.3, "Larger Work").
Depending on `cynic` from `ctl-forge` (behind the opt-in `github-graphql` feature) does **not** relicense `ctl-core`, `ctl-forge`, `verctl`, or `forkctl`: all workspace crates stay `MIT`.
Only modifications to `cynic`'s own MPL-2.0 source files would require MPL-2.0 disclosure, and `ctl-core` consumes `cynic` unmodified from crates.io.
Adding `"MPL-2.0"` to `[licenses].allow` in [deny.toml][deny-toml] is therefore safe and documented.
`cynic-codegen` (`3.14.0`) depends on `syn 2` (already skipped in `deny.toml` for `garde_derive`) and `thiserror 1.x` while `ctl-core` uses `thiserror 2.x`; record a scoped `thiserror@1` skip in `deny.toml` until upstream upgrades.

## 5. Codegen workspace architecture

Borrowing directly from [nishiki/codegen][nishiki-codegen] and [nishiki's rust-codegen research][nishiki-research]:

1. Keep `codegen/` as an **excluded standalone Cargo workspace** (`exclude = ["bench", "codegen"]`, `[workspace]`, `publish = false`) built in `target/codegen`.
   Putting `codegen` inside root `[workspace.members]` (as `lookup` did) unifies generator dependencies into root builds, `cargo-deny`, and `check:size`.
2. Use `progeny` as a Rust library inside `codegen/`, declarative `askama` `.rs.j2` templates for module glue and feature wrappers, and `syn` + `quote` + `prettyplease` for AST post-processing and deterministic formatting.
3. Commit generated Rust under `crates/forge/src/` with `// @generated` headers, skip writes when bytes are unchanged, exclude raw `openapi/` specs from `cargo package`, and fail CI on staleness via `mise run codegen --check`.
4. Pair with a weekly freshness workflow (modelled on [lookup/openapi-freshness.yml][lookup-freshness]) that checks both `api.github.com.2026-03-10.json` and `schema.docs.graphql`, opening an additive PR or a breaking-change issue.

## 6. Pure-Rust Git push status in `gitoxide`

Verified in [GitoxideLabs/gitoxide crate-status.md][gix-status]: `gix` implements `clone`, `fetch`, and `ls-refs`, while `push` / `send-pack` remains unchecked (`[ ] push`).
Extracting [verctl-git/src/push.rs][verctl-push] and [pack.rs][verctl-pack] into a provider-agnostic `ctl-git` crate (replacing hardcoded `x-access-token` with generic HTTP credentials) remains necessary and avoids duplicating Smart HTTP v1 + PACK v2 across `verctl` and `forkctl`.

[gh-rest-spec]: https://github.com/github/rest-api-description
[gh-api-versions]: https://docs.github.com/en/rest/about-the-rest-api/api-versions
[gh-public-schema]: https://docs.github.com/en/graphql/overview/public-schema
[gh-docs-gql]: https://github.com/github/docs/blob/main/src/graphql/data/fpt/schema.docs.graphql
[gh-gql-schema]: https://docs.github.com/public/fpt/schema.docs.graphql
[gitlab-openapi]: https://docs.gitlab.com/api/openapi/
[gitea-openapi]: https://docs.gitea.com/api/
[verctl-github]: https://github.com/victor-software-house/verctl/tree/3962f0d5/crates/github/src
[verctl-push]: https://github.com/victor-software-house/verctl/blob/3962f0d5/crates/git/src/push.rs
[verctl-pack]: https://github.com/victor-software-house/verctl/blob/3962f0d5/crates/git/src/push/pack.rs
[progeny-repo]: https://github.com/romnn/progeny
[progeny-tier]: https://github.com/romnn/progeny/blob/main/corpus/tier.toml
[progenitor-repo]: https://github.com/oxidecomputer/progenitor
[progenitor-395]: https://github.com/oxidecomputer/progenitor/issues/395
[ploidy-repo]: https://github.com/linabutler/ploidy
[o2r-repo]: https://github.com/gpu-cli/openapi-to-rust
[oas3-repo]: https://github.com/eklipse2k8/oas3-gen
[cynic-repo]: https://codeberg.org/obmarg/cynic
[gql-client-repo]: https://github.com/graphql-rust/graphql-client
[lookup-repo]: https://github.com/victor-software-house/lookup
[lookup-freshness]: https://github.com/victor-software-house/lookup/blob/main/.github/workflows/openapi-freshness.yml
[nishiki-repo]: https://github.com/victor-software-house/nishiki
[nishiki-codegen]: https://github.com/victor-software-house/nishiki/blob/main/codegen/Cargo.toml
[nishiki-research]: https://github.com/victor-software-house/nishiki/blob/main/openspec/research/2026-11-10-rust-codegen-practice.md
[gix-status]: https://github.com/GitoxideLabs/gitoxide/blob/main/crate-status.md
[deny-toml]: ../../../../deny.toml
