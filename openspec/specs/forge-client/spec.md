# forge-client Specification

## Purpose

Define the opt-in `ctl-forge` client crate: granular feature gating, tool-agnostic token resolution, HTTPS and host allowlisting, `progeny`-generated GitHub `2026-03-10` REST domains, `cynic`-checked GraphQL, and offline codegen drift checks.

## Requirements

### Requirement: Granular opt-in `ctl-forge` features isolate compile and binary cost

`ctl-core` SHALL expose `ctl-forge` only behind opt-in `forge*` features, all disabled by default.
GitHub REST domains SHALL be gated independently (`forge-github-git`, `forge-github-repos`, `forge-github-pulls`, `forge-github-issues`, `forge-github-actions`, `forge-github-checks`, `forge-github-orgs`, `forge-github-users`), and GraphQL SHALL be gated behind `forge-github-graphql`.

#### Scenario: Consumer enables only git, repos, and pulls domains

- **WHEN** a consumer enables `ctl-core` features `["forge-github-git", "forge-github-repos", "forge-github-pulls", "forge-blocking"]`
- **THEN** `actions`, `issues`, `checks`, `orgs`, `users`, and `cynic` GraphQL modules are excluded from compilation

#### Scenario: Consumer without forge features

- **WHEN** a consumer depends on `ctl-core` with `default-features = false, features = ["app"]`
- **THEN** `cargo tree` contains neither `ctl-forge`, `reqwest`, `jiff`, nor `cynic`

### Requirement: Token resolution follows fixed precedence without secret-manager coupling

`TokenResolver::resolve` SHALL check sources in order: explicit token, non-empty configured environment variables (GitHub default `GITHUB_TOKEN`, then `GH_TOKEN`), then an optional configured command parsed with `shell-words` and executed directly without a shell.
Empty strings SHALL count as unset, and `resolve` SHALL never invoke `gh`, `fnox`, or 1Password.

#### Scenario: Environment variable precedence

- **WHEN** `GITHUB_TOKEN` is `""` and `GH_TOKEN` is `"tok-2"`
- **THEN** `TokenResolver::resolve` returns `"tok-2"` without running the configured token command

#### Scenario: Configured token command fallback

- **WHEN** neither `GITHUB_TOKEN` nor `GH_TOKEN` is set and `command` is `"printf %s tok-cmd"`
- **THEN** `TokenResolver::resolve` executes `printf` directly without a shell and returns `"tok-cmd"`

### Requirement: Missing token error includes a pre-filled token creation URL

When no token resolves for GitHub, `TokenResolver::resolve` SHALL return `AuthError::MissingToken` containing `https://<host>/settings/tokens/new?scopes=<csv>&description=<encoded>` built from the caller's required scopes and description.

#### Scenario: Missing token with repo and workflow scopes

- **WHEN** no token source is set for host `github.com`, scopes `["repo", "workflow"]`, and description `"forkctl"`
- **THEN** the error contains `https://github.com/settings/tokens/new?scopes=repo,workflow&description=forkctl`

### Requirement: Host allowlist and HTTPS prevent sending tokens to arbitrary or cleartext hosts

`ctl-forge` SHALL require `https` (plain `http` only via an explicit loopback-only opt-in) and an allowlisted host for every remote, effective API base URL (`GITHUB_API_URL`, `GitHubConfig::api_base_url`), and GraphQL endpoint before token resolution or HTTP traffic, using `redirect::Policy::none()`.
GitHub defaults SHALL allow `github.com` (normalizing `ssh.github.com`) and `api.github.com`, plus caller-configured enterprise hosts; unlisted or cleartext URLs SHALL fail closed.

#### Scenario: Cleartext HTTP `GITHUB_API_URL` rejected before token resolution

- **WHEN** `GITHUB_API_URL` is `http://api.github.com` without the loopback-only opt-in
- **THEN** constructing the REST or GraphQL client fails with an insecure-scheme error without resolving tokens or issuing any HTTP request

#### Scenario: Unlisted host rejected before token resolution

- **WHEN** a GitHub client is constructed for host `attacker.example.test` with default allowed hosts (`["github.com"]`)
- **THEN** construction returns an invalid-host error without resolving tokens or sending any HTTP request

#### Scenario: Unlisted `GITHUB_API_URL` host rejected before token resolution

- **WHEN** `GITHUB_API_URL` is `https://attacker.example.test/api/v3` while allowed hosts contain only `["github.com"]`
- **THEN** constructing the REST or GraphQL client fails with an invalid-host error without resolving tokens or issuing any HTTP request

### Requirement: Generated GitHub REST client pins stable API version `2026-03-10`

The `progeny`-generated GitHub REST client SHALL send `X-GitHub-Api-Version: 2026-03-10` by default (overridable via `GitHubConfig::api_version`), respect `GITHUB_API_URL` or custom enterprise hosts (`https://<host>/api/v3`), and expose high-level helpers for `commit_exists`, `create_ref`, `set_default_branch`, `find_open_pr` (same-repository head only), `create_pr`, `update_pr`, and `get_pr_head`.

#### Scenario: Create branch ref and update default branch

- **WHEN** `create_ref` is called for `refs/heads/downstream` at `<sha>` followed by `set_default_branch("downstream")`
- **THEN** `POST /repos/{owner}/{name}/git/refs` and `PATCH /repos/{owner}/{name}` send `Authorization: Bearer <token>` and `X-GitHub-Api-Version: 2026-03-10`

#### Scenario: Same-repository pull request filter

- **WHEN** `find_open_pr` lists two open pull requests for head `forkctl/proposal/main`, one from a fork and one from the target repository
- **THEN** `find_open_pr` returns only the pull request whose head repository equals the target repository

### Requirement: GitHub GraphQL client validates operations against `schema.docs.graphql`

When `forge-github-graphql` is enabled, `ctl-forge` SHALL provide `cynic`-checked GraphQL execution against `schema.docs.graphql` over the same authenticated redirect-free `reqwest::Client`.

#### Scenario: GraphQL mutation uses shared auth and redacts errors

- **WHEN** a `cynic` GraphQL mutation executes against a mock `/graphql` endpoint returning HTTP 401 echoing the token
- **THEN** the request carries `Authorization: Bearer <token>` and the returned error replaces the token with `<redacted>`

### Requirement: Offline codegen check catches drift between specs and generated Rust

`mise run codegen --check` SHALL regenerate GitHub REST bindings from vendored `api.github.com.2026-03-10.json` using the excluded `codegen/` workspace and exit non-zero if any committed generated file differs.

#### Scenario: Stale generated file fails codegen check

- **WHEN** a generated file under `crates/forge/src/github/generated/` is edited without updating `crates/forge/openapi/`
- **THEN** `mise run codegen --check` exits non-zero and names the stale path
