//! Structured CLI diagnostics with source-span breadcrumbs, underlined
//! labels, notes, help footers, declarative error catalogs, and pluggable
//! formatters.
//!
//! Enable the opt-in `diagnostics` Cargo feature to construct
//! [`struct@Diagnostic`] values with [`bok::Builder`] or derive them directly
//! with [`derive@Diagnostic`], render them through `annotate-snippets` using
//! ctl-core's active [`Theme`](crate::Theme), terminal width, and color
//! policy, and serialize them into [`ErrorBody`](crate::model::ErrorBody)
//! without breaking existing JSON envelopes.

mod bridge;
mod catalog;
#[doc(hidden)]
pub mod dsl;
mod format;
mod markdown;
mod model;
mod render;
mod sanitize;

use std::num::NonZeroU8;

pub use bridge::{DiagnosticError, DiagnosticResultExt};
pub use catalog::BuiltinError;
pub use ctl_macros::Diagnostic;
pub use format::{
    DefaultDiagnosticFormatter, DiagnosticDecor, DiagnosticFormatter, DiagnosticRenderConfig,
    DiagnosticStyle, HyperlinkSetting, SecretFieldMatcher,
};
pub use model::{Diagnostic, LabeledSpan, Severity, SourceText, SpanRole, SpanVisibility};
pub use render::render_diagnostic;
#[cfg(feature = "view")]
pub(crate) use render::{ColorDecision, render_diagnostic_with_style};
pub use sanitize::{sanitize_rich_text, sanitize_text};
use thiserror::Error;

/// Convert a domain error into a structured [`struct@Diagnostic`].
pub trait IntoDiagnostic {
    /// Convert this value into a [`struct@Diagnostic`] ready for terminal
    /// rendering or JSON envelope serialization.
    fn into_diagnostic(self) -> Diagnostic;
}

impl IntoDiagnostic for Diagnostic {
    fn into_diagnostic(self) -> Diagnostic {
        self
    }
}

/// Errors returned when validating or constructing diagnostic metadata.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
#[non_exhaustive]
pub enum DiagnosticConfigError {
    /// Exit code `0` is reserved for successful command termination.
    #[error("diagnostic exit code must be non-zero")]
    ZeroExitCode,
}

impl DiagnosticConfigError {
    /// Convert a raw exit code into [`NonZeroU8`], returning
    /// [`Self::ZeroExitCode`] on `0`.
    ///
    /// # Errors
    ///
    /// Returns [`Self::ZeroExitCode`] when `code == 0`.
    pub const fn non_zero_exit(code: u8) -> Result<NonZeroU8, Self> {
        match NonZeroU8::new(code) {
            Some(non_zero) => Ok(non_zero),
            None => Err(Self::ZeroExitCode),
        }
    }
}

#[cfg(test)]
mod derive_tests;
#[cfg(test)]
mod tests;
