//! Shared test harnesses for the `ctl-core` integration test binary.

#[cfg(feature = "help")]
use std::path::{Path, PathBuf};

#[cfg(any(
    feature = "app",
    all(feature = "input", feature = "fixture"),
    all(feature = "input-toml", not(feature = "input-yaml"))
))]
pub(crate) mod child;
#[cfg(feature = "app")]
pub(crate) mod live;
#[cfg(feature = "mcp-unixd")]
pub(crate) mod mcp_sandbox;
#[cfg(all(
    feature = "fixture",
    feature = "app",
    any(feature = "shell-init", feature = "completion")
))]
pub(crate) mod shells;
#[cfg(all(feature = "shell-init", feature = "app", feature = "fixture"))]
pub(crate) mod terminal;

/// The committed parity corpus directory under `crates/core/tests/parity/`.
#[cfg(feature = "help")]
pub(crate) fn parity_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/parity")
}
