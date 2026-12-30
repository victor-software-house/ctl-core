# git-transport Specification

## Purpose

Define the opt-in `ctl-git` transport crate: zero-overhead feature boundaries, remote URL normalization and credential redaction, and provider-agnostic Smart HTTP v1 push with HTTPS, host allowlists, and exact leases.

## Requirements

### Requirement: Optional `ctl-git` feature boundary preserves existing tiers

`ctl-core` SHALL expose `ctl-git` only behind opt-in `git` and `git-push` features, both disabled by default.
Building `ctl-core` without `git` or `git-push` SHALL add neither `gix` nor `reqwest` to the dependency graph.

#### Scenario: Consumer without git features

- **WHEN** a consumer depends on `ctl-core` with `default-features = false, features = ["app", "input", "usage"]`
- **THEN** `cargo tree` contains neither `ctl-git`, `gix`, nor `reqwest`

#### Scenario: Consumer enabling `git` without `git-push`

- **WHEN** a consumer enables `ctl-core` feature `git` without `git-push`
- **THEN** remote URL parsing and `gix` repository helpers compile and `reqwest` is absent from `cargo tree`

### Requirement: Remote URL parser normalizes Git forms and redacts userinfo

`ctl_git::parse_remote` SHALL accept `https://`, `http://`, `ssh://`, and scp-style `[user@]host:owner/repo` URLs with optional `.git` suffix and port, returning `RemoteRepo { host, owner, name }` with port stripped.
`ctl_text::redact_userinfo` SHALL strip credentials before `@` in `scheme://` URLs.

#### Scenario: SSH URL with port

- **WHEN** `parse_remote("ssh://git@git.example.test:2222/acme/app.git")` is called
- **THEN** it returns `RemoteRepo { host: "git.example.test", owner: "acme", name: "app" }`

#### Scenario: URL carrying credentials

- **WHEN** `redact_userinfo("https://user:secret@git.example.test/acme/app.git")` is called
- **THEN** it returns `"https://git.example.test/acme/app.git"`

### Requirement: Smart HTTP push enforces HTTPS, host allowlist, exact leases, and secret redaction

`ctl_git::push_ref` SHALL run Smart HTTP v1 `git-receive-pack` over `reqwest::blocking` with `redirect::Policy::none()`, generic `HttpAuth`, and exact `Lease` modes (`Unconditional`, `ExpectAbsent`, `ExpectOid`).
It SHALL require `https` and a caller-allowlisted host before ref discovery or sending credentials (plain `http` only via an explicit loopback-only opt-in), abort with `PushError::RemoteAdvanced` on lease mismatch, and redact secrets in all errors.

#### Scenario: Cleartext HTTP remote rejected before ref discovery

- **WHEN** `push_ref` is called for `http://github.com/acme/app.git` with allowed hosts `["github.com"]`
- **THEN** `push_ref` returns an insecure-scheme error without sending `GET /info/refs` or attaching credentials

#### Scenario: Unlisted push host rejected before ref discovery

- **WHEN** `push_ref` is called for `https://attacker.example.test/acme/app.git` with allowed hosts `["github.com"]`
- **THEN** `push_ref` returns an invalid-host error without sending `GET /info/refs` or attaching credentials

#### Scenario: Exact lease mismatch aborts before upload

- **WHEN** `push_ref` is called with `Lease::ExpectOid(oid_a)` and ref discovery advertises `oid_b`
- **THEN** `push_ref` returns `PushError::RemoteAdvanced` naming `oid_a` and `oid_b`
- **AND** no `POST /git-receive-pack` request is sent

#### Scenario: ExpectAbsent creates a missing ref

- **WHEN** `push_ref` is called with `Lease::ExpectAbsent` and ref discovery omits `refs/heads/downstream`
- **THEN** `POST /git-receive-pack` sends the null OID as `old_oid` and succeeds on `unpack ok` plus `ok refs/heads/downstream`

#### Scenario: Server error redacts secret

- **WHEN** the remote returns HTTP 401 whose body echoes the secret string
- **THEN** the returned error replaces the secret with `<redacted>`
