# ctl-git

Pure-Rust Git repository inspection helpers, remote URL normalization, and opt-in Smart HTTP v1 (`git-receive-pack`) + PACK v2 push for `ctl` CLIs.

## What it provides

- Remote URL parsing (`RemoteRepo`, `RepoSlug`, `parse_remote`, `parse_slug`) across `https://`, `http://`, `ssh://`, and scp-style remotes.
- Pure-Rust `gix` local repository inspection (`discover`, `origin_url`, `remote_url`, `head_oid`).
- Opt-in provider-agnostic Smart HTTP v1 `git-receive-pack` push (`push_ref`, `PushRequest`, `Lease`, `HttpAuth`, `AllowedHosts`) enforcing HTTPS, host allowlists, exact compare-and-swap leases, `redirect::Policy::none()`, and secret redaction.

## Example

```rust
use ctl_git::{RemoteRepo, parse_remote};

let repo = parse_remote("ssh://git@git.example.test:2222/acme/app.git").unwrap();
assert_eq!(
    repo,
    RemoteRepo {
        host: "git.example.test".to_owned(),
        owner: "acme".to_owned(),
        name: "app".to_owned(),
    }
);
```

## Features

- Default (`[]`): `gix` local repository helpers and remote URL parsing with no HTTP dependency.
- `push`: enables Smart HTTP v1 `git-receive-pack` + PACK v2 push over `reqwest::blocking` and `flate2`.

## Documentation

API documentation lives on [docs.rs/ctl-git](https://docs.rs/ctl-git).

## License

MIT
