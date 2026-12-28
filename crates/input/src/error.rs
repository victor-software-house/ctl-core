//! Input errors, limit breaches, fault wording, and source-location placing.

pub(crate) mod exceeded;
pub(crate) mod input_error;
#[cfg(feature = "source-context")]
pub(crate) mod leading_context;
pub(crate) mod messages;
pub(crate) mod placing;
