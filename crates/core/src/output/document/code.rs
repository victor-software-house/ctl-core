//! Structured code-block node for [`Document`](super::Document).

use unindent::unindent;

/// A fenced or preformatted block of source code with an optional language tag.
///
/// In `markdown` output, a `CodeBlock` renders as a backtick-fenced code block
/// tagged with its language (auto-sizing the fence past any internal backtick
/// run). In `pretty` output, it renders preformatted lines and, when the
/// `highlight` feature is enabled with colour active, syntax-highlights
/// recognized languages through `nishiki`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CodeBlock {
    language: Option<String>,
    source: String,
}

impl CodeBlock {
    /// Build a code block tagged with `language` (such as `"sh"`, `"toml"`,
    /// `"yaml"`, `"json"`, or `"rust"`). A blank language string becomes
    /// untagged.
    #[must_use]
    pub fn new(language: impl Into<String>, source: impl Into<String>) -> Self {
        let language = language.into();
        let trimmed = language.trim();
        let language = (!trimmed.is_empty()).then(|| trimmed.to_owned());
        Self {
            language,
            source: source.into(),
        }
    }

    /// Build an untagged code block.
    #[must_use]
    pub fn plain(source: impl Into<String>) -> Self {
        Self {
            language: None,
            source: source.into(),
        }
    }

    /// Build a language-tagged code block after stripping shared leading
    /// indentation with [`unindent::unindent`] (matching `indoc!`).
    ///
    /// Relative indentation inside `source` is preserved. Call [`Self::new`]
    /// when intentional base indentation must stay untouched.
    #[must_use]
    pub fn dedent(language: impl Into<String>, source: impl Into<String>) -> Self {
        let raw = source.into();
        Self::new(language, unindent(&raw))
    }

    /// Build an untagged code block after stripping shared leading indentation
    /// with [`unindent::unindent`] (matching `indoc!`).
    #[must_use]
    pub fn dedent_plain(source: impl Into<String>) -> Self {
        let raw = source.into();
        Self::plain(unindent(&raw))
    }

    /// The optional language identifier (for example `"sh"` or `"toml"`).
    #[must_use]
    pub fn language(&self) -> Option<&str> {
        self.language.as_deref()
    }

    /// The raw source text of the block.
    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }
}
