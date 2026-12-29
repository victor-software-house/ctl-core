//! Diagnostic rendering configuration, pluggable localization formatter trait,
//! and secret-field redaction matcher.

use std::ops::Range;

use bok::{EnumStr, Getter, With};

#[cfg(any(
    test,
    feature = "input-yaml",
    feature = "input-json",
    feature = "input-jsonc",
    feature = "input-toml"
))]
use super::sanitize::{LeadingTruncation, scan_secret_value_ranges_with_truncation};
use super::{catalog::BuiltinError, model::Diagnostic, sanitize::scan_secret_value_ranges};
use crate::{color::ColorMode, render::DEFAULT_FALLBACK_WIDTH, theme::Theme};

/// Layout verbosity for terminal diagnostic rendering.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, EnumStr)]
#[bok(rename_all = "snake_case")]
pub enum DiagnosticStyle {
    /// Full `annotate-snippets` report with source excerpts and underlines.
    #[default]
    Full,
    /// Single-line summary plus notes and help without source-code excerpts.
    Compact,
    /// Screen-reader and Braille-friendly text without box-drawing graphics.
    NoGraphics,
}

/// Line-drawing character set for `annotate-snippets` frames.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, EnumStr)]
#[bok(rename_all = "snake_case")]
pub enum DiagnosticDecor {
    /// Rounded Unicode box-drawing glyphs (`╭▸`, `│`, `━`, `╰`).
    #[default]
    Unicode,
    /// Plain ASCII glyphs (`-->`, `|`, `^`, `=`).
    Ascii,
}

/// Whether OSC 8 hyperlinks are emitted on diagnostic code IDs when styled.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, EnumStr)]
#[bok(rename_all = "snake_case")]
pub enum HyperlinkSetting {
    /// Emit OSC 8 links only when color is enabled and a URL is attached.
    #[default]
    Enabled,
    /// Suppress OSC 8 links even when color is enabled.
    Disabled,
}

/// Configuration for rendering a [`Diagnostic`] to terminal output.
#[derive(Clone, Copy, Debug, Eq, PartialEq, With, Getter)]
#[bok(const, getter(copy))]
pub struct DiagnosticRenderConfig {
    /// Full snippet, compact summary, or no-graphics mode.
    style: DiagnosticStyle,
    /// Unicode or ASCII snippet borders.
    decor: DiagnosticDecor,
    /// Explicit terminal width in cells (`None` uses
    /// [`DEFAULT_FALLBACK_WIDTH`]).
    width: Option<usize>,
    /// Color policy applied to the snippet renderer.
    color: ColorMode,
    /// Semantic color palette mapped onto `annotate-snippets` styles.
    theme: Theme,
    /// Whether OSC 8 hyperlinks are written on diagnostic IDs.
    hyperlinks: HyperlinkSetting,
}

impl Default for DiagnosticRenderConfig {
    fn default() -> Self {
        Self::new()
    }
}

impl DiagnosticRenderConfig {
    /// Default full Unicode configuration using [`ColorMode::Auto`] and
    /// [`Theme::default`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            style: DiagnosticStyle::Full,
            decor: DiagnosticDecor::Unicode,
            width: None,
            color: ColorMode::Auto,
            theme: Theme::new(),
            hyperlinks: HyperlinkSetting::Enabled,
        }
    }

    /// Compact configuration suppressing source-code excerpts while keeping
    /// single-line summaries, notes, and help footers.
    #[must_use]
    pub const fn compact() -> Self {
        Self::new().with_style(DiagnosticStyle::Compact)
    }

    /// Effective column width used for wrapping snippet lines.
    #[must_use]
    pub fn resolved_width(self) -> usize {
        match self.width {
            Some(width) if width > 0 => width,
            _ => usize::from(DEFAULT_FALLBACK_WIDTH),
        }
    }
}

/// Deferred formatter hook that resolves or localizes a [`Diagnostic`] from its
/// structured [`Diagnostic::code`] before terminal or JSON rendering.
///
/// Implementations translate or customize `title`, span `label`s, `notes`, and
/// `helps` while preserving `code`, `severity`, `exit_code`, and span byte
/// ranges so terminal and JSON outputs stay aligned.
pub trait DiagnosticFormatter: Send + Sync {
    /// Resolve or localize `diagnostic` before rendering or serialization.
    fn format(&self, diagnostic: Diagnostic) -> Diagnostic;
}

/// Default formatter backed by `src/assets/errors.toml`.
///
/// Fills missing titles, default help footers, and documentation URLs for
/// built-in `ctl.*` codes while leaving caller-supplied wording untouched.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DefaultDiagnosticFormatter;

impl DiagnosticFormatter for DefaultDiagnosticFormatter {
    fn format(&self, diagnostic: Diagnostic) -> Diagnostic {
        let Some(entry) = BuiltinError::by_code(diagnostic.code()) else {
            return diagnostic;
        };
        let mut out = diagnostic;
        if out.title().is_empty() {
            out = out.with_title(entry.title());
        }
        if out.helps().is_empty() && !entry.help().is_empty() {
            out = out.with_helps([entry.help()]);
        }
        if out.url().is_none() && !entry.docs_url().is_empty() {
            out = out.with_url(entry.docs_url());
        }
        out
    }
}

/// Default field-name segments treated as secret when redacting input source
/// excerpts.
const DEFAULT_SECRET_SEGMENTS: &[&str] = &[
    "secret",
    "token",
    "password",
    "passwd",
    "api_key",
    "apikey",
    "private_key",
    "credential",
    "credentials",
    "authorization",
    "auth_token",
    "access_key",
];

/// Identifies secret-tagged field paths whose source spans must be masked as
/// `<redacted>` before rendering excerpts.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SecretFieldMatcher {
    segments: Vec<String>,
}

impl Default for SecretFieldMatcher {
    fn default() -> Self {
        Self {
            segments: DEFAULT_SECRET_SEGMENTS
                .iter()
                .map(|seg| (*seg).to_owned())
                .collect(),
        }
    }
}

impl SecretFieldMatcher {
    /// Create a matcher with no built-in secret segments.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            segments: Vec::new(),
        }
    }

    /// Add an extra ASCII case-insensitive field segment name or substring
    /// pattern treated as secret.
    #[must_use]
    pub fn with_field(mut self, segment: impl Into<String>) -> Self {
        self.segments.push(segment.into().to_ascii_lowercase());
        self
    }

    /// Add multiple ASCII case-insensitive field segment names or substring
    /// patterns treated as secret.
    #[must_use]
    pub fn with_fields(mut self, segments: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.segments
            .extend(segments.into_iter().map(|s| s.into().to_ascii_lowercase()));
        self
    }

    /// Return `true` when `field_path` (such as `auth.api_key` or
    /// `servers[0].token`) matches any configured secret segment.
    #[must_use]
    pub fn is_secret(&self, field_path: &str) -> bool {
        if field_path.is_empty() {
            return false;
        }
        field_path
            .split(['.', '[', ']'])
            .filter(|part| !part.is_empty())
            .any(|part| {
                let lower = part.to_ascii_lowercase();
                self.segments
                    .iter()
                    .any(|pattern| lower == *pattern || lower.contains(pattern.as_str()))
            })
    }

    /// Scan `source` for TOML, YAML, or JSON/JSONC key-value entries whose key
    /// matches [`Self::is_secret`] and return the byte ranges of their values
    /// so parse errors and unannotated context lines never expose secrets.
    #[must_use]
    pub fn redact_value_ranges(&self, source: &str) -> Vec<Range<usize>> {
        if self.segments.is_empty() || source.is_empty() {
            return Vec::new();
        }
        scan_secret_value_ranges(source, self)
    }

    #[cfg(any(
        test,
        feature = "input-yaml",
        feature = "input-json",
        feature = "input-jsonc",
        feature = "input-toml"
    ))]
    pub(crate) fn redact_excerpt_ranges(
        &self,
        source: &str,
        leading: LeadingTruncation,
    ) -> Vec<Range<usize>> {
        if self.segments.is_empty() || source.is_empty() {
            return Vec::new();
        }
        scan_secret_value_ranges_with_truncation(source, self, leading)
    }
}
