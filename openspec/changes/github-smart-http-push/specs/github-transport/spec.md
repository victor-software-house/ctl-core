# github-transport Delta Specification

## ADDED Requirements

### Requirement: Optional feature boundary preserves existing tiers

`ctl-core` SHALL expose `ctl-github` only behind its opt-in `github` feature, disabled by default.
Building `ctl-core` without `github` SHALL add neither `gix` nor `reqwest` to the dependency graph.

#### Scenario: Consumer without github feature

- **WHEN** a consumer depends on `ctl-core` with `default-features = false, features = ["app", "input", "usage"]`
- **THEN** `cargo tree` contains neither `ctl-github`, `gix`, nor `reqwest`

### Requirement: Token resolution follows fixed precedence without external login fallback

`TokenResolver::resolve` SHALL check sources in order: explicit token, non-empty `GITHUB_TOKEN`, non-empty `GH_TOKEN`, then an optional configured command parsed with `shell-words` and run directly without a shell.
Empty strings SHALL count as unset, and `resolve` SHALL never invoke `gh`.

#### Scenario: Environment variable precedence

- **WHEN** `GITHUB_TOKEN` is `""` and `GH_TOKEN` is `"tok-2"`
- **THEN** `TokenResolver::resolve` returns `"tok-2"` without running the configured token command

#### Scenario: Configured token command fallback

- **WHEN** neither `GITHUB_TOKEN` nor `GH_TOKEN` is set and `command` is `"printf %s tok-cmd"`
- **THEN** `TokenResolver::resolve` executes `printf` directly without a shell and returns `"tok-cmd"`

### Requirement: Missing token error includes a pre-filled token creation URL

When no token resolves, `TokenResolver::resolve` SHALL return `AuthError::MissingToken` containing a pre-filled GitHub classic token URL (`https://<host>/settings/tokens/new?scopes=<csv>&description=<encoded>`) built from the caller's required scopes and description.

#### Scenario: Missing token with repo and workflow scopes

- **WHEN** no token source is set for host `github.com`, scopes `["repo", "workflow"]`, and description `"forkctl"`
- **THEN** the error contains `https://github.com/settings/tokens/new?scopes=repo,workflow&description=forkctl`

### Requirement: Remote URL parser normalizes GitHub forms and redacts userinfo

`parse_remote` SHALL accept `https://`, `http://`, `ssh://`, and scp-style `[user@]host:owner/repo` URLs with optional `.git` suffix and port, returning `Repo { host, owner, name }` with port stripped.
`redact_userinfo` SHALL strip credentials before `@` in `scheme://` URLs.

#### Scenario: SSH URL with port

- **WHEN** `parse_remote("ssh://git@ghe.example.com:2222/acme/app.git")` is called
- **THEN** it returns `Repo { host: "ghe.example.com", owner: "acme", name: "app" }`

#### Scenario: URL carrying credentials

- **WHEN** `redact_userinfo("https://user:secret@github.com/acme/app.git")` is called
- **THEN** it returns `"https://github.com/acme/app.git"`

### Requirement: Host allowlist prevents sending tokens to arbitrary hosts

`GitHubClient` and `push_ref` SHALL send tokens only to `github.com` (normalizing `ssh.github.com` to `github.com`) or an explicitly allowed GitHub Enterprise host configured by the caller.
Any other host SHALL fail closed before token resolution or any HTTP request.

#### Scenario: Unlisted host rejected before network I/O

- **WHEN** `GitHubClient` or `push_ref` is constructed for host `attacker.example.com` with default allowed hosts (`["github.com"]`)
- **THEN** it returns an invalid-host error without resolving tokens or issuing any HTTP request

### Requirement: Blocking REST client manages refs, default branch, and pull requests

`GitHubClient` SHALL provide blocking REST methods for `commit_exists`, `create_ref`, `set_default_branch`, `find_open_pr` (matching only same-repository heads), `create_pr` (supporting `draft`), `update_pr`, and `get_pr_head`.
Every request SHALL send `Bearer` auth and respect `GITHUB_API_URL` or custom enterprise hosts.

#### Scenario: Create branch ref and update default branch

- **WHEN** `create_ref` is called for `refs/heads/downstream` at `<sha>` followed by `set_default_branch("downstream")`
- **THEN** `POST /repos/{owner}/{name}/git/refs` and `PATCH /repos/{owner}/{name}` execute against the configured API base URL with the bearer token

#### Scenario: Same-repository pull request filter

- **WHEN** `find_open_pr` lists two open pull requests for head `forkctl/proposal/main`, one from a fork and one from the target repository
- **THEN** `find_open_pr` returns only the pull request whose head repository equals the target repository

### Requirement: Smart HTTP push enforces exact leases and redacts tokens

`push_ref` SHALL perform Smart HTTP v1 `git-receive-pack` over `reqwest::blocking` using Basic `x-access-token:<token>` and honor `Lease::Unconditional`, `Lease::ExpectAbsent`, and `Lease::ExpectOid`.
A lease mismatch SHALL fail with `PushError::RemoteAdvanced` before posting a packfile, and every error message SHALL redact the token.

#### Scenario: Exact lease mismatch aborts before upload

- **WHEN** `push_ref` is called with `Lease::ExpectOid(oid_a)` and ref discovery advertises `oid_b`
- **THEN** `push_ref` returns `PushError::RemoteAdvanced` naming `oid_a` and `oid_b`
- **AND** no `POST /git-receive-pack` request is sent

#### Scenario: ExpectAbsent creates a missing ref

- **WHEN** `push_ref` is called with `Lease::ExpectAbsent` and ref discovery does not list `refs/heads/downstream`
- **THEN** `POST /git-receive-pack` sends the null OID as `old_oid` and succeeds on `unpack ok` plus `ok refs/heads/downstream`

#### Scenario: Server error redacts token

- **WHEN** the remote returns HTTP 401 whose body echoes the token string
- **THEN** the returned error replaces the token with `<redacted>`
