//! Embedded static assets included at compile time.

/// Template for the bash `init` hook script.
#[cfg(feature = "shell-init")]
pub(crate) const BASH_INIT_TEMPLATE: &str = include_str!("assets/shell_init.bash.tmpl");
