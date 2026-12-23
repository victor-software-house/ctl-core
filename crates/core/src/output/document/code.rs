//! Structured code-block node for [`Document`](super::Document).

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

    /// Build a language-tagged code block after stripping common leading
    /// indentation and a single empty leading or trailing line.
    ///
    /// Relative indentation inside `source` is preserved. Call [`Self::new`]
    /// when intentional base indentation must stay untouched.
    #[must_use]
    pub fn dedent(language: impl Into<String>, source: impl Into<String>) -> Self {
        let raw = source.into();
        Self::new(language, dedent_source(&raw))
    }

    /// Build an untagged code block after stripping common leading indentation
    /// and a single empty leading or trailing line.
    #[must_use]
    pub fn dedent_plain(source: impl Into<String>) -> Self {
        let raw = source.into();
        Self::plain(dedent_source(&raw))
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

/// Strip one blank leading/trailing line and the shared leading space/tab
/// indentation across non-empty lines while keeping relative indentation.
#[must_use]
pub(crate) fn dedent_source(raw: &str) -> String {
    let normalized = raw.replace("\r\n", "\n");
    let mut lines: Vec<&str> = normalized.split('\n').collect();
    if lines
        .first()
        .is_some_and(|line| line.bytes().all(|b| matches!(b, b' ' | b'\t')))
    {
        lines.remove(0);
    }
    if lines
        .last()
        .is_some_and(|line| line.bytes().all(|b| matches!(b, b' ' | b'\t')))
    {
        let _ = lines.pop();
    }
    let min_indent = lines
        .iter()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            line.bytes()
                .take_while(|b| matches!(b, b' ' | b'\t'))
                .count()
        })
        .min()
        .unwrap_or(0);
    let mut out = String::with_capacity(normalized.len());
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            out.push('\n');
        }
        if line.trim().is_empty() {
            continue;
        }
        let trim_at = min_indent.min(line.len());
        out.push_str(&line[trim_at..]);
    }
    out
}
