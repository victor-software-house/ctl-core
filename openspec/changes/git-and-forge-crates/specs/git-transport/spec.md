# git-transport Delta Specification

## ADDED Requirements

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
`ctl_git::redact_userinfo` SHALL strip credentials before `@` in `scheme://` URLs.

#### Scenario: SSH URL with port

- **WHEN** `parse_remote("ssh://git@git.example.test:2222/acme/app.git")` is called
- **THEN** it returns `RemoteRepo { host: "git.example.test", owner: "acme", name: "app" }`

#### Scenario: URL carrying credentials

- **WHEN** `redact_userinfo("https://user:secret@git.example.test/acme/app.git")` is called
- **THEN** it returns `"https://git.example.test/acme/app.git"`

### Requirement: Provider-agnostic Smart HTTP push enforces exact leases and redacts secrets

`ctl_git::push_ref` SHALL perform Smart HTTP v1 `git-receive-pack` over `reqwest::blocking` with `redirect::Policy::none()`, accepting generic `HttpAuth::Basic { username, secret }` or `HttpAuth::Bearer(secret)` and enforcing `Lease::Unconditional`, `Lease::ExpectAbsent`, and `Lease::ExpectOid`.
A lease mismatch SHALL return `PushError::RemoteAdvanced` before packing or posting objects, and every error message SHALL redact the secret.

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
