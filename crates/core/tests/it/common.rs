//! Shared test harnesses for the `ctl-core` integration test binary.

#[cfg(any(
    feature = "app",
    all(feature = "input", feature = "fixture"),
    all(feature = "input-toml", not(feature = "input-yaml"))
))]
pub(crate) mod child;
#[cfg(feature = "app")]
pub(crate) mod live;
#[cfg(all(
    feature = "fixture",
    feature = "app",
    any(feature = "shell-init", feature = "completion")
))]
pub(crate) mod shells;
#[cfg(all(feature = "shell-init", feature = "app", feature = "fixture"))]
pub(crate) mod terminal;
