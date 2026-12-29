//! Bridges between [`Diagnostic`], [`CommandError`], and `ctl-input`'s
//! [`InputError`](crate::input::InputError).

#[cfg(any(
    feature = "input-yaml",
    feature = "input-json",
    feature = "input-jsonc",
    feature = "input-toml"
))]
use std::num::NonZeroU8;
use std::ops::Deref;

use thiserror::Error;

#[cfg(feature = "app")]
use super::model::Severity;
use super::{IntoDiagnostic, model::Diagnostic};
#[cfg(any(
    feature = "input-yaml",
    feature = "input-json",
    feature = "input-jsonc",
    feature = "input-toml"
))]
use super::{
    catalog::BuiltinError,
    format::SecretFieldMatcher,
    model::{LabeledSpan, SourceText, SpanRole, SpanVisibility},
    sanitize::LeadingTruncation,
};
#[cfg(feature = "app")]
use crate::app::CommandError;
#[cfg(any(
    feature = "input-yaml",
    feature = "input-json",
    feature = "input-jsonc",
    feature = "input-toml"
))]
use crate::{
    document::{Text, text},
    input::{InputError, LeadingContext, Problem},
};

/// Typed wrapper returning a [`Diagnostic`] through `Result<_,
/// DiagnosticError>` without losing its structured payload.
///
/// The inner [`Diagnostic`] is boxed so `Result<T, DiagnosticError>` stays
/// pointer-sized on the happy path.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
#[error("{0}")]
pub struct DiagnosticError(Box<Diagnostic>);

impl DiagnosticError {
    /// Wrap any [`IntoDiagnostic`] value as a [`DiagnosticError`].
    #[must_use]
    pub fn from_diagnostic(value: impl IntoDiagnostic) -> Self {
        Self(Box::new(value.into_diagnostic()))
    }

    /// Borrow the underlying [`Diagnostic`].
    #[must_use]
    pub fn diagnostic(&self) -> &Diagnostic {
        &self.0
    }

    /// Unwrap the underlying [`Diagnostic`].
    #[must_use]
    pub fn into_diagnostic(self) -> Diagnostic {
        *self.0
    }
}

impl AsRef<Diagnostic> for DiagnosticError {
    fn as_ref(&self) -> &Diagnostic {
        &self.0
    }
}

impl Deref for DiagnosticError {
    type Target = Diagnostic;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl From<Diagnostic> for DiagnosticError {
    fn from(diagnostic: Diagnostic) -> Self {
        Self(Box::new(diagnostic))
    }
}

impl From<DiagnosticError> for Diagnostic {
    fn from(error: DiagnosticError) -> Self {
        *error.0
    }
}

impl IntoDiagnostic for DiagnosticError {
    fn into_diagnostic(self) -> Diagnostic {
        *self.0
    }
}

/// Extension methods lifting `Result<T, E>` where `E: IntoDiagnostic` into
/// `Result<T, DiagnosticError>` so handlers can propagate structured
/// diagnostics through `?` into `anyhow::Result<T>` and [`App::run`](crate::App::run).
pub trait DiagnosticResultExt<T> {
    /// Convert the `Err` branch into a [`DiagnosticError`] preserving code,
    /// severity, exit code, source spans, notes, helps, and causes.
    ///
    /// # Errors
    ///
    /// Returns [`DiagnosticError`] converted from the underlying `Err` value.
    fn into_diagnostic_err(self) -> Result<T, DiagnosticError>;
}

impl<T, E: IntoDiagnostic> DiagnosticResultExt<T> for Result<T, E> {
    fn into_diagnostic_err(self) -> Result<T, DiagnosticError> {
        self.map_err(DiagnosticError::from_diagnostic)
    }
}

#[cfg(feature = "app")]
impl From<&CommandError> for Diagnostic {
    fn from(error: &CommandError) -> Self {
        let code = error.code_name().unwrap_or("ctl.command.failed").to_owned();
        Self::builder()
            .severity(Severity::Error)
            .code(code)
            .title(error.to_string())
            .exit_code(error.exit_status())
            .build()
    }
}

#[cfg(feature = "app")]
impl From<CommandError> for Diagnostic {
    fn from(error: CommandError) -> Self {
        Self::from(&error)
    }
}

#[cfg(any(
    feature = "input-yaml",
    feature = "input-json",
    feature = "input-jsonc",
    feature = "input-toml"
))]
impl Diagnostic {
    /// Convert an [`InputError`] into a [`Diagnostic`], redacting any span
    /// whose field path matches `secrets`.
    #[must_use]
    pub fn from_input_error(error: &InputError, secrets: &SecretFieldMatcher) -> Self {
        let catalog = input_catalog_entry(error);
        let title = input_title(error);
        let mut sources = Vec::new();
        if let Some(excerpt) = error.source_excerpt() {
            let leading = leading_truncation_for(excerpt.leading_context(), secrets);
            sources.push(
                SourceText::builder()
                    .name(error.name.as_str())
                    .text(excerpt.text())
                    .line_start(excerpt.line_start())
                    .redacted_ranges(secrets.redact_excerpt_ranges(excerpt.text(), leading))
                    .build(),
            );
        }

        let spans: Vec<LabeledSpan> = error
            .problems
            .iter()
            .enumerate()
            .map(|(index, problem)| problem_to_span(error, problem, index, secrets))
            .collect();

        let exit_code = NonZeroU8::new(catalog.exit_code()).unwrap_or(NonZeroU8::MIN);
        let helps: Vec<Text> = if catalog.help().is_empty() {
            Vec::new()
        } else {
            vec![Text::plain(catalog.help())]
        };
        let url = (!catalog.docs_url().is_empty()).then(|| catalog.docs_url().to_owned());
        Self::builder()
            .severity(catalog.parsed_severity())
            .code(catalog.code())
            .title(title)
            .exit_code(exit_code)
            .sources(sources)
            .spans(spans)
            .helps(helps)
            .maybe_url(url)
            .build()
    }
}

#[cfg(any(
    feature = "input-yaml",
    feature = "input-json",
    feature = "input-jsonc",
    feature = "input-toml"
))]
impl From<&InputError> for Diagnostic {
    fn from(error: &InputError) -> Self {
        Self::from_input_error(error, &SecretFieldMatcher::default())
    }
}

#[cfg(any(
    feature = "input-yaml",
    feature = "input-json",
    feature = "input-jsonc",
    feature = "input-toml"
))]
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "LeadingContext is non_exhaustive; future variants default to LeadingTruncation::None"
)]
fn leading_truncation_for(
    context: &LeadingContext,
    secrets: &SecretFieldMatcher,
) -> LeadingTruncation {
    match context {
        LeadingContext::MidLine => LeadingTruncation::MidLine,
        LeadingContext::YamlBlock { key, key_indent } if secrets.is_secret(key) => {
            LeadingTruncation::YamlBlock {
                key_indent: *key_indent,
            }
        }
        LeadingContext::TomlTripleQuote { key, delim } if secrets.is_secret(key) => {
            LeadingTruncation::TomlTripleQuote { delim: *delim }
        }
        _ => LeadingTruncation::None,
    }
}

#[cfg(any(
    feature = "input-yaml",
    feature = "input-json",
    feature = "input-jsonc",
    feature = "input-toml"
))]
fn input_catalog_entry(error: &InputError) -> BuiltinError {
    match (
        error.io_failure().is_some(),
        error
            .problems
            .iter()
            .any(|problem| !problem.field.is_empty()),
    ) {
        (true, _) => BuiltinError::input_io(),
        (false, true) => BuiltinError::input_validate(),
        (false, false) => BuiltinError::input_parse(),
    }
}

#[cfg(any(
    feature = "input-yaml",
    feature = "input-json",
    feature = "input-jsonc",
    feature = "input-toml"
))]
fn input_title(error: &InputError) -> Text {
    match error.problems.as_slice() {
        [single] if single.field.is_empty() => Text::plain(single.message.as_str()),
        [single] => text! { code(single.field.as_str()) ": " (single.message.as_str()) },
        many => {
            let count = many.len();
            let noun = if count == 1 { "problem" } else { "problems" };
            text! { code(error.name.as_str()) " has " #(count) " " (noun) }
        }
    }
}

#[cfg(any(
    feature = "input-yaml",
    feature = "input-json",
    feature = "input-jsonc",
    feature = "input-toml"
))]
fn problem_to_span(
    error: &InputError,
    problem: &Problem,
    index: usize,
    secrets: &SecretFieldMatcher,
) -> LabeledSpan {
    let rebased_range = error
        .source_excerpt()
        .zip(problem.span.clone())
        .and_then(|(excerpt, span)| excerpt.rebase_span(span));
    let label = if problem.field.is_empty() {
        Text::plain(problem.message.as_str())
    } else {
        text! { code(problem.field.as_str()) ": " (problem.message.as_str()) }
    };
    let visibility = if secrets.is_secret(&problem.field) {
        SpanVisibility::Redacted
    } else {
        SpanVisibility::Visible
    };
    let role = if index == 0 { SpanRole::Primary } else { SpanRole::Secondary };
    LabeledSpan::builder()
        .source(error.name.as_str())
        .maybe_range(rebased_range)
        .maybe_line(problem.line)
        .maybe_column(problem.column)
        .maybe_field((!problem.field.is_empty()).then_some(problem.field.as_str()))
        .role(role)
        .label(label)
        .visibility(visibility)
        .build()
}
