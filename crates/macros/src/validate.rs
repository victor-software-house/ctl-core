//! Compile-time static validators anchored on the exact offending token `Span`.

use proc_macro2::Span;

use crate::cursor::Diagnostics;

const MAX_SLUG_LEN: usize = 64;
const MAX_DESCRIPTION_LEN: usize = 1024;
const MAX_COMPATIBILITY_LEN: usize = 500;
const MAX_LINK_LEN: usize = 2083;

/// Validate an `agentskills.io` skill name or topic slug at compile time.
pub(crate) fn validate_slug(span: Span, raw: &str, field: &str, diag: &mut Diagnostics) -> bool {
    if raw.is_empty() {
        diag.error(span, format!("invalid skill {field}: must not be empty"));
        return false;
    }
    if raw.len() > MAX_SLUG_LEN {
        diag.error(
            span,
            format!(
                "invalid skill {field}: length {} exceeds maximum {MAX_SLUG_LEN}",
                raw.len()
            ),
        );
        return false;
    }
    if raw.starts_with('-') || raw.ends_with('-') {
        diag.error(
            span,
            format!("invalid skill {field}: `{raw}` must not start or end with `-`"),
        );
        return false;
    }
    if raw.contains("--") {
        diag.error(
            span,
            format!("invalid skill {field}: `{raw}` must not contain consecutive `--`"),
        );
        return false;
    }
    if !raw
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        diag.error(
            span,
            format!(
                "invalid skill {field}: `{raw}` must contain only lowercase ASCII letters, digits, and `-`"
            ),
        );
        return false;
    }
    true
}

/// Validate a static `agentskills.io` `description` literal.
pub(crate) fn validate_description(span: Span, raw: &str, diag: &mut Diagnostics) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        diag.error(span, "invalid skill description: must not be empty");
        return false;
    }
    if raw != trimmed {
        diag.error(
            span,
            "invalid skill description: static description must not have leading or trailing whitespace",
        );
        return false;
    }
    let count = raw.chars().count();
    if count > MAX_DESCRIPTION_LEN {
        diag.error(
            span,
            format!(
                "invalid skill description: length {count} exceeds maximum {MAX_DESCRIPTION_LEN}"
            ),
        );
        return false;
    }
    true
}

/// Validate a static `compatibility` literal.
pub(crate) fn validate_compatibility(span: Span, raw: &str, diag: &mut Diagnostics) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        diag.error(span, "invalid skill compatibility: must not be empty");
        return false;
    }
    if raw != trimmed {
        diag.error(
            span,
            "invalid skill compatibility: static compatibility must not have leading or trailing whitespace",
        );
        return false;
    }
    let count = raw.chars().count();
    if count > MAX_COMPATIBILITY_LEN {
        diag.error(
            span,
            format!(
                "invalid skill compatibility: length {count} exceeds maximum {MAX_COMPATIBILITY_LEN}"
            ),
        );
        return false;
    }
    true
}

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

/// Validate a static URL literal matching `ctl_text::Link::new`.
pub(crate) fn validate_url(span: Span, raw: &str, diag: &mut Diagnostics) -> bool {
    if raw.len() > MAX_LINK_LEN {
        diag.error(
            span,
            format!(
                "invalid link URL: length {} exceeds maximum {MAX_LINK_LEN} bytes",
                raw.len()
            ),
        );
        return false;
    }
    let has_scheme = ["http", "https", "file"].iter().any(|scheme| {
        raw.split_at_checked(scheme.len())
            .is_some_and(|(head, rest)| {
                head.eq_ignore_ascii_case(scheme)
                    && rest
                        .strip_prefix("://")
                        .is_some_and(|tail| !tail.is_empty())
            })
    });
    if !has_scheme {
        diag.error(
            span,
            format!("invalid link URL `{raw}`: must start with http://, https://, or file:// followed by content"),
        );
        return false;
    }
    if let Some(ch) = raw.chars().find(|ch| !ch.is_ascii_graphic()) {
        diag.error(
            span,
            format!("invalid link URL `{raw}`: character {ch:?} must be percent-encoded"),
        );
        return false;
    }
    true
}

/// Report case-insensitive duplicate topic slugs or aliases anchored on the
/// duplicate literal's `Span`.
pub(crate) fn validate_unique_topic_names(entries: &[(Span, String)], diag: &mut Diagnostics) {
    for (index, (span, name)) in entries.iter().enumerate() {
        if let Some((_, earlier)) = entries[..index]
            .iter()
            .find(|(_, prev)| prev.eq_ignore_ascii_case(name))
        {
            diag.error(
                *span,
                format!("duplicate topic slug or alias `{name}` (conflicts with `{earlier}`)"),
            );
        }
    }
}
