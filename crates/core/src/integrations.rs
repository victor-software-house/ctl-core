//! External integrations: GitHub Actions annotations, JSON Schema registry,
//! and garde validation rules.

pub mod github_actions;
#[cfg(feature = "schema")]
pub mod schema;
#[cfg(feature = "validate")]
pub mod validate;
