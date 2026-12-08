//! Output pipeline modules: colour policy, structured models, semantic
//! documents, output formats, rendering, and views.

pub mod color;
#[cfg(feature = "document")]
pub mod document;
pub mod format;
pub mod model;
#[cfg(feature = "render")]
pub mod render;
#[cfg(feature = "view")]
pub mod view;
