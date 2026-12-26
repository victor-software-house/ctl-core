# ctl-forge

Generated forge API clients, tool-agnostic credential resolution, host allowlists, and redirect-free HTTP utilities for `ctl` CLIs.

## What it provides

- `AllowedHosts` (including `with_url`) enforcing HTTPS (with an explicit loopback-only opt-in for local tests) and host allowlists before token lookup or network I/O.
- `Token`, `SensitiveHeader`, `TokenResolver`, and standalone `run_token_command` (explicit -> env vars -> optional `shell-words` command, pre-filled GitHub classic token URL, zero secret-manager or `gh` coupling).
- Redirect-free `reqwest::Client` builder (`build_redirect_free_client`) and `RetryPolicy`.
- Opt-in `progeny`-generated GitHub REST (`2026-03-10`) domain modules plus high-level helpers (`commit_exists`, `create_ref`, `get_ref`, `update_ref`, `delete_ref`, `set_default_branch`, `find_open_pr`, `create_pr`, `update_pr`, `get_pr_head`, `map_rest_error`, `read_response_bytes`) and typed `GitHubError` predicates.
- Opt-in `cynic`-checked GitHub GraphQL client (`github-graphql`) and single-threaded Tokio `BlockingRunner` (`blocking`).

## Example

```rust
use ctl_forge::{AllowedHosts, TokenResolver};

let hosts = AllowedHosts::github_default();
hosts.validate_url("https://api.github.com").expect("api.github.com is allowed");

let resolver = TokenResolver::fixed("ghp_example");
let token = resolver.resolve().expect("token resolves");
assert_eq!(format!("{token:?}"), "Token(<redacted>)");
```

## Features

- Default (`[]`): host allowlist, `TokenResolver`, `SensitiveHeader`, redirect-free HTTP builder, and `RetryPolicy`.
- `blocking`: single-threaded Tokio `BlockingRunner` bridge.
- `github-git`, `github-repos`, `github-pulls`, `github-issues`, `github-actions`, `github-checks`, `github-orgs`, `github-users`: independently gated GitHub REST (`2026-03-10`) domain modules.
- `github`: all curated GitHub REST domains (excludes GraphQL).
- `github-graphql`: `cynic`-checked GitHub GraphQL support against `schema.docs.graphql`.

## Documentation

API documentation lives on [docs.rs/ctl-forge](https://docs.rs/ctl-forge).

## License

MIT
