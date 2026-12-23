//! Macro-only static diagnostics anchored on exact offending token `Span`s.
//!
//! Slug, description, compatibility, and URL rules live once in `ctl-core` and
//! `ctl-text` and execute through span-anchored `const { ... }` checks emitted
//! by the macros. This module holds only checks that depend on macro-level
//! spans across multiple fields (such as duplicate topic names) or plain text
//! fields without a dedicated `const` newtype.

use proc_macro2::Span;

use crate::cursor::Diagnostics;

/// Validate that a static text field (`summary`, `license`, `example`, etc.)
/// is non-blank.
pub(crate) fn validate_non_empty(
    span: Span,
    raw: &str,
    field: &str,
    diag: &mut Diagnostics,
) -> bool {
    if raw.trim().is_empty() {
        diag.error(span, format!("invalid {field}: must not be empty"));
        return false;
    }
    true
}

/// Report case-insensitive duplicate topic slugs or aliases anchored on the
/// duplicate literal's `Span`.
pub(crate) fn validate_unique_topic_names(entries: &[(Span, String)], diag: &mut Diagnostics) {
    for (index, (span, name)) in entries.iter().enumerate() {
        if let Some((_, earlier)) = entries
            .iter()
            .take(index)
            .find(|(_, prev)| prev.eq_ignore_ascii_case(name))
        {
            diag.error(
                *span,
                format!("duplicate topic slug or alias `{name}` (conflicts with `{earlier}`)"),
            );
        }
    }
}
