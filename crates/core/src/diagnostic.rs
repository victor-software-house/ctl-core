//! Structured CLI diagnostics with source-span breadcrumbs, underlined
//! labels, notes, help footers, declarative error catalogs, and pluggable
//! formatters.
//!
//! Enable the opt-in `diagnostics` Cargo feature to construct [`Diagnostic`]
//! values with [`bok::Builder`], render them through `annotate-snippets` using
//! ctl-core's active [`Theme`](crate::Theme), terminal width, and color
//! policy, and serialize them into [`ErrorBody`](crate::model::ErrorBody)
//! without breaking existing JSON envelopes.

#[cfg(feature = "app")]
mod bridge;
mod catalog;
mod format;
mod model;
mod render;
mod sanitize;

use std::num::NonZeroU8;

#[cfg(feature = "app")]
pub use bridge::DiagnosticError;
pub use catalog::BuiltinError;
pub use format::{
    DefaultDiagnosticFormatter, DiagnosticDecor, DiagnosticFormatter, DiagnosticRenderConfig,
    DiagnosticStyle, HyperlinkSetting, SecretFieldMatcher,
};
pub use model::{Diagnostic, LabeledSpan, Severity, SourceText, SpanRole, SpanVisibility};
pub use render::render_diagnostic;
#[cfg(feature = "view")]
pub(crate) use render::{ColorDecision, render_diagnostic_with_style};
pub use sanitize::sanitize_text;
use thiserror::Error;

/// Convert a domain error into a structured [`Diagnostic`].
pub trait IntoDiagnostic {
    /// Convert this value into a [`Diagnostic`] ready for terminal rendering
    /// or JSON envelope serialization.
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
mod tests;
