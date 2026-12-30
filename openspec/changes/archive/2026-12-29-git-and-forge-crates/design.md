# Design: Shared `ctl-git` and `ctl-forge` leaf crates

Research evidence and generator benchmarks live in [research.md][research].

## Context

`ctl-core` is a virtual Cargo workspace whose leaf crates release at one version and stay opt-in behind features on the `ctl-core` facade ([AGENTS.md][agents]).
Currently `verctl` owns pure-Rust Smart HTTP push (`verctl-git/src/push.rs`), remote parsing, and an `octocrab`-backed GitHub client where two-thirds of API calls bypass `octocrab`'s builders, while `forkctl` shells out to `git push` and `gh`.
`qctl`, `kiban`, and `hakkiri` need neither `gix` nor HTTP crates.

## Decisions

### 1. Two independent leaf crates: `ctl-git` and `ctl-forge`

Split Git transport from forge APIs into two sibling leaf crates with no dependency on each other:

1. **`ctl-git`** (`crates/git/`, facade features `git`, `git-push`):
   - `git`: pure-Rust `gix` repo helpers, remote URL parsing (`RemoteRepo`, `parse_remote`, `parse_slug`, `redact_userinfo`), and host normalization.
   - `git-push`: provider-agnostic Smart HTTP v1 `git-receive-pack` + PACK v2 push (`push_ref`, `Lease`, `HttpAuth`) over `gix`, `flate2` (`zlib-rs`), and `reqwest::blocking`.
2. **`ctl-forge`** (`crates/forge/`, facade features `forge`, `forge-blocking`, `forge-github`, `forge-github-{git,repos,pulls,issues,actions,checks,orgs,users}`, `forge-github-graphql`):
   - `forge`: provider-agnostic host allowlist, `TokenResolver`, `Token` (redacted `Debug`), `SensitiveHeader`, redirect-free `reqwest::Client` builder (`redirect::Policy::none()`), and retry/rate-limit helpers.
   - `forge-github-*`: generated GitHub REST domain modules (`X-GitHub-Api-Version: 2026-03-10`), GitHub Smart HTTP credential helper (`x-access-token`), and high-level helpers (`ensure_branch`, `set_default_branch`, PR lifecycle) composed on the generated client.
   - `forge-github-graphql`: `cynic`-checked GitHub GraphQL client bound to `schema.docs.graphql`.
   - `forge-blocking`: thin single-threaded `tokio` `block_on` bridge for synchronous CLIs (`forkctl`, `verctl`).

- **Alternative considered:** One `ctl-github` crate bundling both Smart HTTP push and GitHub REST. That coupled standard Git wire protocol to one forge and forced REST-only consumers to pull `gix` while forcing `gix`-only consumers (`pm`) to pull forge APIs.
- **Alternative considered:** One `ctl-git` crate with a `github` feature. Splitting `ctl-git` and `ctl-forge` matches `ctl-bundle-contract` rule 1 (one exported home per concept) and lets future forges (`forge-gitlab`, `forge-forgejo`) evolve independently of `gix`.

### 2. Provider-agnostic Smart HTTP `git-receive-pack` with exact `Lease`

Generalize [verctl-git/src/push.rs][verctl-push] so `ctl_git::push_ref` accepts generic `HttpAuth` (`Basic { username, secret }` or `Bearer(secret)`), a caller-supplied host allowlist (`AllowedHosts`), and a typed `Lease`:

- `Lease::Unconditional`: read advertised OID (or null OID when absent) and push against it.
- `Lease::ExpectAbsent`: require the remote ref to be absent; send null OID as `old_oid`.
- `Lease::ExpectOid(ObjectId)`: require the advertised remote OID to match exactly; send it as `old_oid`.

`push_ref` validates that the remote URL uses `https` and that its host is in the caller's allowlist before ref discovery or sending credentials (plain `http` is permitted only via an explicit loopback-only opt-in for local tests).

A mismatch returns `PushError::RemoteAdvanced { ref_name, expected, actual }` before packing or uploading objects; server-side `old_oid` validation closes races atomically with no force fallback.
The Smart HTTP remote URL is always built from the web host (`https://<host>/<owner>/<name>.git`), never a REST API base URL.

- **Alternative considered:** Shelling out to `git push --force-with-lease` with hook-disabling config. That keeps a `git` subprocess dependency and entangles CLIs with operator hooks and SSH config.
- **Alternative considered:** Switching HTTP transport to `ureq` to avoid `tokio`. `verctl`, `pm`, `lookup`, and `gix` already standardize on `reqwest 0.13` + `rustls` + `aws-lc-rs`, and `tokio` is not forbidden; introducing a second HTTP stack would fragment the family without migrating every consumer.

### 3. `progeny` OpenAPI codegen in an excluded `codegen/` workspace

Generate GitHub REST bindings from GitHub's latest stable OpenAPI 3.1 description (`descriptions-next/api.github.com/api.github.com.2026-03-10.json` in [github/rest-api-description][gh-rest-spec]) using [progeny][progeny-repo] (`0.3.0`) inside an **excluded standalone workspace** at `codegen/` (`exclude = ["bench", "codegen"]`, `[workspace]`, `publish = false`, `CARGO_TARGET_DIR = "target/codegen"`), following [nishiki/codegen][nishiki-codegen]:

1. `codegen/` reads `.config/forge-schemas.toml`, slices the vendored OpenAPI 3.1 spec to complete forge OpenAPI tag domains (`git`, `repos`, `pulls`, `issues`, `actions`, `checks`, `orgs`, `users`), invokes `progeny` as a library with `date-time = "jiff"`, lenient response decoding, and hand-written `serde` impls.
2. `codegen/` walks the emitted operation-to-type graph with `syn`, attaches `#[cfg(feature = "github-<tag>")]` (or `#[cfg(any(...))]` for shared types) to every method and schema, renders module wrappers via declarative `askama` `.rs.j2` templates, formats with `prettyplease`, writes `// @generated` files into `crates/forge/src/github/generated/`, and skips writes when bytes are unchanged.
3. Raw specs under `crates/forge/openapi/` are excluded from `cargo package` (`exclude = ["openapi/"]`), keeping published crate tarballs compact.
4. Callers enable only the domains they need (for example `forkctl` enables `git`, `repos`, `pulls`; `verctl` enables `git`, `repos`, `pulls`, `issues`, `actions`).
   Under `[profile.release]` (`opt-level = "s"`, `lto = "fat"`, `codegen-units = 1`, `strip = "symbols"`), fat LTO dead-code-eliminates every uncalled operation inside enabled domains so final binaries ship only called endpoints.
5. `mise run codegen --check` fails CI on any drift between vendored specs and committed generated Rust.

- **Alternative considered:** Borrowing `progenitor` from `lookup`. Oxide's own tracking issue [progenitor#395][progenitor-395] for GitHub's spec remains open with 7+ blockers, and `progenitor` does not support OpenAPI 3.1.
- **Alternative considered:** Using `ploidy` for built-in feature gates. `ploidy-util` hard-depends on `chrono` and `base64 0.22` (violating `deny.toml` `multiple-versions = "deny"`), lacks header parameter support, and drops non-lowest 2xx responses.
- **Alternative considered:** Hand-writing 6-10 REST endpoints. That forces a `ctl-core` release every time a CLI needs one more endpoint and provides no compile-time schema guarantee against upstream changes.
- **Alternative considered:** Putting `codegen` inside root `[workspace.members]`. That unifies generator dependencies (`libyaml-safer`, `matchit`, `askama`, `prettyplease`) into root builds and `check:size`.
- **Override and disable paths:** All generated domains are disabled by default; callers opt in per domain via `github-<tag>` (or `forge-github-<tag>` on `ctl-core`). Callers can override the GitHub API version header via `GitHubConfig::api_version`, and override the base URL via `GITHUB_API_URL` or `GitHubConfig::api_base_url`; the effective API base URL and GraphQL endpoint MUST use `https` (plain `http` only via an explicit loopback-only opt-in) and pass `AllowedHosts` validation before any token is resolved or attached (with `api.github.com` allowed whenever `github.com` is allowed).

### 4. `cynic` for GitHub GraphQL (`schema.docs.graphql`)

Support GitHub GraphQL behind the opt-in `github-graphql` (`forge-github-graphql`) feature using [cynic][cynic-repo] against vendored `schema.docs.graphql` (`https://docs.github.com/public/fpt/schema.docs.graphql`), registered once in `crates/forge/build.rs` via `cynic-codegen`.
Allow `"MPL-2.0"` in [deny.toml][deny-toml] with an explicit comment explaining that `MPL-2.0` is file-level weak copyleft and leaves `ctl-core` `MIT`.

- **Alternative considered:** Hand-written raw GraphQL JSON strings. That provides no compile-time validation against GitHub's GraphQL schema when mutations or input types change.
- **Alternative considered:** `graphql-client`. Maintained only passively since 2026-12-01.
- **Override and disable paths:** Consumers that do not need GraphQL (such as `forkctl`) leave `forge-github-graphql` disabled and pay zero `cynic` compile time or binary bytes.

### 5. Tool-agnostic `TokenResolver`, host allowlist, and secret redaction

Resolve credentials in strict order via `ctl_forge::TokenResolver`:

1. Explicit in-memory token supplied by the caller.
2. Configured environment variables in priority order (GitHub default: `GITHUB_TOKEN`, then `GH_TOKEN`; empty counts as unset).
3. Optional token command parsed via `shell-words` and executed directly without a shell; trimmed first stdout line is the token.

Never invoke `gh`, never couple to `fnox` or 1Password, and defer OS keychain integration to a separate change.
When no token resolves, return `AuthError::MissingToken` carrying a pre-filled classic token URL (`https://<host>/settings/tokens/new?scopes=<csv>&description=<encoded>`).
Before resolving any token or sending HTTP traffic, validate the parsed remote host against the caller's allowlist (GitHub default: `github.com`, normalizing `ssh.github.com` to `github.com`, plus explicitly allowed enterprise hosts).
Build every `reqwest::Client` with `redirect::Policy::none()`, mark auth headers sensitive (`HeaderValue::set_sensitive(true)`), strip URLs via `reqwest::Error::without_url`, and scrub tokens from error bodies and `Debug` impls.

- **Alternative considered:** Falling back to `gh auth token` or OS keychain. Falling back to `gh` reintroduces a CLI binary dependency and hides push identity; keychain adds platform-native signing dependencies outside this scope.
- **Override and disable paths:** Pass `TokenResolver::fixed(token)` to bypass env/command lookup, `TokenResolver::env_only()` to disable command execution, and `AllowedHosts::with_extra(...)` for enterprise hosts.

### 6. Weekly schema freshness and future forge provider re-check

Add a weekly GitHub Actions workflow (`.github/workflows/forge-schema-freshness.yml`, modelled on `lookup`) that fetches GitHub's `api.github.com.2026-03-10.json` and `schema.docs.graphql`, validates integrity, runs `mise run codegen` + `mise run codegen --check`, opens an additive PR on non-breaking updates, and opens an issue + fails on breaking removals.
Future forge providers (GitLab OpenAPI 3.0 `doc/api/openapi/openapi_v3.yaml`, Gitea/Forgejo OpenAPI 3.0.3 / Swagger 2.0) are intentionally **not** generated in this change.
Before planning or implementing any future forge provider, operators MUST re-verify its current upstream OpenAPI URL, latest stable API version, dialect, and `progeny` compatibility.

### 7. Public API invariants: `bok` builders, `thiserror 2.x` errors, and `ctl-macros` DSL rule

Follow the workspace Rust API rules established for `ctl-core`:

1. Use `bok` (`default-features = false`, `features = ["builder"]`, `syn 3`, `#[bok(derive(Debug))]`) layered typestate builders for `GitHubConfig`, `TokenResolver`, `AllowedHosts`, and `PushRequest` so required fields and mutually exclusive modes are enforced at compile time rather than hand-rolled setters.
2. Derive all public library error types with `thiserror` 2.x (`default-features = false`, `Send + Sync + 'static`, chaining causes via `source()`, never exposing `anyhow::Error` or `String`), and annotate public conversion/extension traits with `#[diagnostic::on_unimplemented]` and internal blanket impls with `#[diagnostic::do_not_recommend]`.
3. Do not introduce recursive `macro_rules!` TT-munchers for user-facing declarative APIs (such as auth or GraphQL helpers). If a user-facing declarative macro is ever needed, implement it in `ctl-macros` as an error-recovering `proc_macro2` + `quote` proc-macro (no `syn 2`) with span-preserving `CompleteWithBraces` / `const _: fn()` completion probes so `rust-analyzer` retains autocomplete, hover Rustdocs, and go-to-definition.

- **Alternative considered:** Hand-rolled builder structs and `macro_rules!` helper macros (like `lookup-api-auth`'s `define_api_auth!`). Hand-rolled builders miss compile-time required-field checks, and `macro_rules!` breaks IDE completions on partial input.
- **Override and disable paths:** Callers can construct plain config values directly through `bok` builders with explicit overrides for every default; no macro is required to use `ctl-git` or `ctl-forge`.

## Risks and Trade-offs

- **First `progeny` spike on GitHub `2026-03-10`:** Task 1.1 validates `progeny` generation, per-tag `#[cfg]` slicing, `cargo package` tarball size (<10 MB), and Clippy cleanliness before implementing higher layers. If `progeny` hits an unexpected blocker on a specific GitHub schema, `openapi-to-rust` is the documented fallback.
- **Smart HTTP packfile compression:** PACK v2 without delta compression is fast and minimal for single-commit proposal, Version PR, and base-commit pushes, though suboptimal for multi-thousand-commit histories.
- **Workspace layout and `cynic` transitive versions:** Build `crates/git` and `crates/forge` on the current `0.9.0-rc.10` workspace layout alongside `crates/macros` (`ctl-macros`). `cynic-codegen` (`3.14.0`) depends on `syn 2` (already skipped in [deny.toml][deny-toml] for `garde_derive`) and `thiserror 1.x` (while `ctl-core` uses `thiserror 2.x`); Task 1.2 records a scoped `thiserror@1` skip in `deny.toml` gated behind `forge-github-graphql`.

[research]: research.md
[agents]: ../../../../AGENTS.md
[deny-toml]: ../../../../deny.toml
[verctl-push]: https://github.com/victor-software-house/verctl/blob/3962f0d5/crates/git/src/push.rs
[gh-rest-spec]: https://github.com/github/rest-api-description
[progeny-repo]: https://github.com/romnn/progeny
[progenitor-395]: https://github.com/oxidecomputer/progenitor/issues/395
[nishiki-codegen]: https://github.com/victor-software-house/nishiki/blob/main/codegen/Cargo.toml
[cynic-repo]: https://codeberg.org/obmarg/cynic
