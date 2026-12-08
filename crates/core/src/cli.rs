//! CLI surface modules: flags, parser, help, usage spec, shell, completions,
//! shell init, and manual pages.

#[cfg(feature = "completion")]
pub mod completion;
pub mod flags;
#[cfg(feature = "help")]
pub mod help;
#[cfg(feature = "man")]
pub mod man;
pub mod parser;
#[cfg(feature = "shell")]
pub mod shell;
#[cfg(feature = "shell-init")]
pub mod shell_init;
#[cfg(feature = "usage")]
pub mod usage;
