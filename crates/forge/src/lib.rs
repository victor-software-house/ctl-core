//! Generated forge API clients, tool-agnostic credential resolution, host
//! allowlists, and redirect-free HTTP utilities for `ctl` CLIs.
//!
//! All provider API domains are opt-in behind Cargo features so consumers
//! compile only the endpoints they call.

#![cfg_attr(docsrs, feature(doc_cfg))]

pub mod auth;
pub mod github;
pub mod hosts;
pub mod http;

#[cfg(feature = "blocking")]
pub mod blocking;

pub use auth::{AuthError, SensitiveHeader, Token, TokenResolver, run_token_command};
#[cfg(feature = "blocking")]
pub use blocking::{BlockingError, BlockingRunner};
pub use hosts::{AllowedHosts, HostError};
pub use http::{HttpError, RetryPolicy, build_redirect_free_client};

/// Compiles README examples as doctests.
#[doc = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/README.md"))]
#[cfg(doctest)]
pub struct ReadmeDoctests;
