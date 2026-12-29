//! Hidden support primitives used by `#[derive(ctl_core::Diagnostic)]`.
//!
//! Never import this module directly; derive expansions target
//! `::ctl_core::__dsl::diagnostic`.

use std::{borrow::Cow, error::Error, num::NonZeroU8};

use super::model::{Diagnostic, LabeledSpan, Severity, SourceText, SpanRole};
use crate::document::{Link, Text};

/// Compile-time guard asserting that a literal `#[diagnostic(exit_code = N)]`
/// is non-zero.
#[must_use]
pub const fn assert_non_zero_exit(code: u8) -> NonZeroU8 {
    assert!(code != 0, "diagnostic exit_code must be non-zero (1..=255)");
    match NonZeroU8::new(code) {
        Some(non_zero) => non_zero,
        None => NonZeroU8::MIN,
    }
}

/// Polymorphic adapter pushing one, optional, or many [`SourceText`] excerpts
/// into a [`DiagnosticDraft`].
pub trait PushSources {
    /// Push source excerpt(s) into `target`.
    fn push_sources(self, target: &mut Vec<SourceText>);
}

impl PushSources for SourceText {
    fn push_sources(self, target: &mut Vec<SourceText>) {
        target.push(self);
    }
}

impl PushSources for Option<SourceText> {
    fn push_sources(self, target: &mut Vec<SourceText>) {
        if let Some(source) = self {
            target.push(source);
        }
    }
}

impl PushSources for Vec<SourceText> {
    fn push_sources(self, target: &mut Vec<SourceText>) {
        target.extend(self);
    }
}

/// Polymorphic adapter pushing one, optional, or many [`LabeledSpan`] values
/// into a [`DiagnosticDraft`], applying optional role and label overrides.
pub trait PushSpans {
    /// Push span(s) into `target`.
    fn push_spans(
        self,
        target: &mut Vec<LabeledSpan>,
        role: Option<SpanRole>,
        label: Option<&Text>,
    );
}

fn apply_span_overrides(
    mut span: LabeledSpan,
    role: Option<SpanRole>,
    label: Option<&Text>,
) -> LabeledSpan {
    if let Some(role) = role {
        span = span.with_role(role);
    }
    if let Some(label) = label {
        span = span.with_label(label.clone());
    }
    span
}

impl PushSpans for LabeledSpan {
    fn push_spans(
        self,
        target: &mut Vec<LabeledSpan>,
        role: Option<SpanRole>,
        label: Option<&Text>,
    ) {
        target.push(apply_span_overrides(self, role, label));
    }
}

impl PushSpans for Option<LabeledSpan> {
    fn push_spans(
        self,
        target: &mut Vec<LabeledSpan>,
        role: Option<SpanRole>,
        label: Option<&Text>,
    ) {
        if let Some(span) = self {
            target.push(apply_span_overrides(span, role, label));
        }
    }
}

impl PushSpans for Vec<LabeledSpan> {
    fn push_spans(
        self,
        target: &mut Vec<LabeledSpan>,
        role: Option<SpanRole>,
        label: Option<&Text>,
    ) {
        target.extend(
            self.into_iter()
                .map(|span| apply_span_overrides(span, role, label)),
        );
    }
}

/// Polymorphic adapter pushing one, optional, or many semantic [`Text`] entries
/// into a [`DiagnosticDraft`] (`notes`, `helps`, or `causes`).
pub trait PushTexts {
    /// Push semantic text item(s) into `target`.
    fn push_texts(self, target: &mut Vec<Text>);
}

impl PushTexts for Text {
    fn push_texts(self, target: &mut Vec<Text>) {
        target.push(self);
    }
}

impl PushTexts for String {
    fn push_texts(self, target: &mut Vec<Text>) {
        target.push(Text::plain(self));
    }
}

impl PushTexts for &str {
    fn push_texts(self, target: &mut Vec<Text>) {
        target.push(Text::plain(self));
    }
}

impl PushTexts for Cow<'_, str> {
    fn push_texts(self, target: &mut Vec<Text>) {
        target.push(Text::from(self));
    }
}

impl<T: PushTexts> PushTexts for Option<T> {
    fn push_texts(self, target: &mut Vec<Text>) {
        if let Some(item) = self {
            item.push_texts(target);
        }
    }
}

impl<T: PushTexts> PushTexts for Vec<T> {
    fn push_texts(self, target: &mut Vec<Text>) {
        for item in self {
            item.push_texts(target);
        }
    }
}

/// Polymorphic adapter extracting an optional URL string for a
/// [`DiagnosticDraft`].
pub trait PushUrl {
    /// Set the URL on `target` when present and non-empty.
    fn push_url(self, target: &mut Option<String>);
}

impl PushUrl for String {
    fn push_url(self, target: &mut Option<String>) {
        if !self.is_empty() {
            *target = Some(self);
        }
    }
}

impl PushUrl for &str {
    fn push_url(self, target: &mut Option<String>) {
        if !self.is_empty() {
            *target = Some(self.to_owned());
        }
    }
}

impl PushUrl for Link {
    fn push_url(self, target: &mut Option<String>) {
        *target = Some(self.as_str().to_owned());
    }
}

impl<T: PushUrl> PushUrl for Option<T> {
    fn push_url(self, target: &mut Option<String>) {
        if let Some(url) = self {
            url.push_url(target);
        }
    }
}

/// Polymorphic adapter recording an underlying [`Error`] and its `.source()`
/// chain into diagnostic `causes`.
pub trait PushErrorSource {
    /// Walk this error and its `source()` chain into `causes`.
    fn push_error_source(&self, causes: &mut Vec<Text>);
}

impl<E: Error> PushErrorSource for E {
    fn push_error_source(&self, causes: &mut Vec<Text>) {
        causes.push(Text::plain(self.to_string()));
        let mut next = self.source();
        while let Some(err) = next {
            causes.push(Text::plain(err.to_string()));
            next = err.source();
        }
    }
}

/// Incremental builder backing `#[derive(ctl_core::Diagnostic)]` so generated
/// impls stay compact and share one construction path.
#[derive(Debug)]
pub struct DiagnosticDraft {
    severity: Severity,
    code: String,
    title: Text,
    exit_code: NonZeroU8,
    sources: Vec<SourceText>,
    spans: Vec<LabeledSpan>,
    notes: Vec<Text>,
    helps: Vec<Text>,
    causes: Vec<Text>,
    url: Option<String>,
}

impl DiagnosticDraft {
    /// Start a draft with a diagnostic `code` and semantic `title`.
    #[must_use]
    pub fn new(code: impl Into<String>, title: impl Into<Text>) -> Self {
        Self {
            severity: Severity::Error,
            code: code.into(),
            title: title.into(),
            exit_code: NonZeroU8::MIN,
            sources: Vec::new(),
            spans: Vec::new(),
            notes: Vec::new(),
            helps: Vec::new(),
            causes: Vec::new(),
            url: None,
        }
    }

    /// Override diagnostic severity.
    #[must_use]
    pub const fn severity(mut self, severity: Severity) -> Self {
        self.severity = severity;
        self
    }

    /// Override diagnostic code.
    #[must_use]
    pub fn code(mut self, code: impl Into<String>) -> Self {
        self.code = code.into();
        self
    }

    /// Override process exit code.
    #[must_use]
    pub const fn exit_code(mut self, exit_code: NonZeroU8) -> Self {
        self.exit_code = exit_code;
        self
    }

    /// Set documentation URL from a string, [`Link`], or `Option`.
    #[must_use]
    pub fn url(mut self, url: impl PushUrl) -> Self {
        url.push_url(&mut self.url);
        self
    }

    /// Push one, optional, or many [`SourceText`] excerpts.
    #[must_use]
    pub fn sources(mut self, sources: impl PushSources) -> Self {
        sources.push_sources(&mut self.sources);
        self
    }

    /// Push one, optional, or many [`LabeledSpan`] entries with optional role
    /// and label overrides.
    #[must_use]
    pub fn spans(
        mut self,
        spans: impl PushSpans,
        role: Option<SpanRole>,
        label: Option<&Text>,
    ) -> Self {
        spans.push_spans(&mut self.spans, role, label);
        self
    }

    /// Push one, optional, or many semantic notes.
    #[must_use]
    pub fn notes(mut self, notes: impl PushTexts) -> Self {
        notes.push_texts(&mut self.notes);
        self
    }

    /// Push one, optional, or many semantic helps.
    #[must_use]
    pub fn helps(mut self, helps: impl PushTexts) -> Self {
        helps.push_texts(&mut self.helps);
        self
    }

    /// Push one, optional, or many semantic causes.
    #[must_use]
    pub fn causes(mut self, causes: impl PushTexts) -> Self {
        causes.push_texts(&mut self.causes);
        self
    }

    /// Append an underlying error and its `.source()` chain as causes.
    #[must_use]
    pub fn error_source(mut self, err: &impl PushErrorSource) -> Self {
        err.push_error_source(&mut self.causes);
        self
    }

    /// Finalize into a [`Diagnostic`].
    #[must_use]
    pub fn finish(self) -> Diagnostic {
        Diagnostic::builder()
            .severity(self.severity)
            .code(self.code)
            .title(self.title)
            .exit_code(self.exit_code)
            .sources(self.sources)
            .spans(self.spans)
            .notes(self.notes)
            .helps(self.helps)
            .causes(self.causes)
            .maybe_url(self.url)
            .build()
    }
}
