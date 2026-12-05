//! Integration tests that share the `Toy` command fixture, linked as one
//! binary.
#[cfg(feature = "cli")]
mod common;
#[cfg(feature = "cli")]
mod flags_cli;
#[cfg(feature = "help")]
mod help_render;
