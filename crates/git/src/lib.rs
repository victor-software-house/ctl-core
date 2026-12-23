//! Pure-Rust Git repository helpers, remote URL normalization, and opt-in
//! Smart HTTP v1 push (`git-receive-pack`) for `ctl` command-line tools.
//!
//! Enable the `push` feature to add `push` (`push_ref`, `PushRequest`,
//! `Lease`, `HttpAuth`, and `AllowedHosts`) without pulling `reqwest` or
//! `flate2` into consumers that only inspect local repositories.

#![cfg_attr(docsrs, feature(doc_cfg))]

pub mod remote;
pub mod repo;

#[cfg(feature = "push")]
pub mod push;

pub use gix;
#[cfg(feature = "push")]
pub use push::{AllowedHosts, HttpAuth, Lease, PushError, PushOutcome, PushRequest, push_ref};
pub use remote::{
    RemoteError, RemoteRepo, RepoSlug, normalize_host, parse_remote, parse_slug, redact_userinfo,
};
pub use repo::{RepoError, discover, head_oid, origin_url, remote_url};

/// Compiles README examples as doctests.
#[doc = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/README.md"))]
#[cfg(doctest)]
pub struct ReadmeDoctests;
