//! Inline rich text ([`Text`]), styled spans ([`Span`]), and semantic roles
//! ([`Role`]) for [`Document`](super::Document).

use std::{
    borrow::{Borrow, Cow},
    fmt,
    path::Path,
};

use ctl_text::{Link, LinkError};

/// Default separator inserted between elements when formatting a collection of
/// inline spans through [`IntoSpans`].
pub const DEFAULT_SPAN_SEPARATOR: &str = ", ";

/// Values that convert into one or more [`Span`]s of a given [`Role`].
///
/// Single strings (`&str`, `String`, `Cow<'_, str>`) append one span. Fixed
/// arrays, slices, and vectors of string-like items append one span per item
/// joined by `separator` (default `", "` via [`Text::append_spans`]).
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be formatted as inline document spans",
    label = "expected a string (`&str`, `String`) or string collection (`[&str; N]`, `&[&str]`, `Vec<String>`)",
    note = "pass a single string for one span, or an array/slice/Vec to emit spans joined by `, ` (or pass a custom separator)"
)]
pub trait IntoSpans {
    /// Push spans into `target` with `role`, separating multiple items with
    /// `separator` in [`Role::Plain`].
    fn push_spans(self, target: &mut Text, role: Role, separator: &str);
}

impl IntoSpans for &str {
    fn push_spans(self, target: &mut Text, role: Role, _separator: &str) {
        target.push_str_span(role, self);
    }
}

impl IntoSpans for &&str {
    fn push_spans(self, target: &mut Text, role: Role, _separator: &str) {
        target.push_str_span(role, self);
    }
}

impl IntoSpans for String {
    fn push_spans(self, target: &mut Text, role: Role, _separator: &str) {
        target.push_owned_span(role, self);
    }
}

impl IntoSpans for &String {
    fn push_spans(self, target: &mut Text, role: Role, _separator: &str) {
        target.push_str_span(role, self.as_str());
    }
}

impl IntoSpans for Cow<'_, str> {
    fn push_spans(self, target: &mut Text, role: Role, _separator: &str) {
        target.push_owned_span(role, self.into_owned());
    }
}

impl IntoSpans for &Cow<'_, str> {
    fn push_spans(self, target: &mut Text, role: Role, _separator: &str) {
        target.push_str_span(role, self.as_ref());
    }
}

fn push_joined_iter<S: AsRef<str>>(
    iter: impl IntoIterator<Item = S>,
    target: &mut Text,
    role: Role,
    separator: &str,
) {
    let mut first = true;
    for item in iter {
        if !first && !separator.is_empty() {
            target.spans.push(Span::plain(separator));
        }
        first = false;
        target.spans.push(Span::new(role, item.as_ref()));
    }
}

impl<const N: usize, S: AsRef<str>> IntoSpans for [S; N] {
    fn push_spans(self, target: &mut Text, role: Role, separator: &str) {
        push_joined_iter(self, target, role, separator);
    }
}

impl<const N: usize, S: AsRef<str>> IntoSpans for &[S; N] {
    fn push_spans(self, target: &mut Text, role: Role, separator: &str) {
        push_joined_iter(self.iter(), target, role, separator);
    }
}

impl<S: AsRef<str>> IntoSpans for &[S] {
    fn push_spans(self, target: &mut Text, role: Role, separator: &str) {
        push_joined_iter(self.iter(), target, role, separator);
    }
}

impl<S: AsRef<str>> IntoSpans for Vec<S> {
    fn push_spans(self, target: &mut Text, role: Role, separator: &str) {
        push_joined_iter(self, target, role, separator);
    }
}

impl<S: AsRef<str>> IntoSpans for &Vec<S> {
    fn push_spans(self, target: &mut Text, role: Role, separator: &str) {
        push_joined_iter(self.iter(), target, role, separator);
    }
}

/// Text made of [`Span`]s, each carrying a [`Role`].
///
/// A `&str` or `String` converts into plain text, so most methods that take
/// `impl Into<Text>` accept either.
///
/// ```
/// use ctl_core::document::{Role, Text};
///
/// let text = Text::new().code("--force").text(" overwrites ").id("A-1");
/// assert_eq!(text.spans().len(), 3);
/// assert_eq!(text.spans()[0].role(), Role::Code);
/// ```
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Text {
    spans: Vec<Span>,
}

impl Text {
    /// Start text with no spans.
    #[must_use]
    pub const fn new() -> Self {
        Self { spans: Vec::new() }
    }

    /// Start text with one [`Role::Plain`] span holding `value`.
    #[must_use]
    pub fn plain(value: impl Into<String>) -> Self {
        Self::new().span(Role::Plain, value)
    }

    /// Append a span holding `value` in `role`.
    #[must_use]
    pub fn span(mut self, role: Role, value: impl Into<String>) -> Self {
        self.push_owned_span(role, value.into());
        self
    }

    fn push_owned_span(&mut self, role: Role, text: String) {
        self.spans.push(Span {
            role,
            text,
            link: None,
        });
    }

    fn push_str_span(&mut self, role: Role, text: &str) {
        self.push_owned_span(role, text.to_owned());
    }

    /// Append a span holding `value` in `role` that points to `link`.
    ///
    /// Pretty output writes the link as an OSC 8 hyperlink where colour is
    /// enabled, `markdown` writes `[value](link)`, and tabular formats write
    /// `value` alone.
    #[must_use]
    pub fn link(self, role: Role, value: impl Into<String>, link: Link) -> Self {
        self.link_inner(role, value.into(), link)
    }

    fn link_inner(mut self, role: Role, text: String, link: Link) -> Self {
        self.spans.push(Span {
            role,
            text,
            link: Some(link),
        });
        self
    }

    /// Append a span holding `value` in `role` that points to the file or
    /// folder at `path`, as [`Link::file`] builds the link.
    ///
    /// # Errors
    ///
    /// [`LinkError::RelativePath`] when `path` is not absolute, and
    /// [`LinkError::TooLong`] when its link would be over
    /// [`MAX_LINK_LEN`](ctl_text::MAX_LINK_LEN) bytes.
    pub fn file_link(
        self,
        role: Role,
        value: impl Into<String>,
        path: impl AsRef<Path>,
    ) -> Result<Self, LinkError> {
        Ok(self.link(role, value, Link::file(path)?))
    }

    /// Append `value` in [`Role::Plain`]. Chains of [`Self::text`] and role
    /// methods read left to right.
    #[must_use]
    pub fn text(self, value: impl Into<String>) -> Self {
        self.span(Role::Plain, value)
    }

    /// Append `value` in [`Role::Code`]: an inline command, flag, field name,
    /// or literal.
    #[must_use]
    pub fn code(self, value: impl Into<String>) -> Self {
        self.span(Role::Code, value)
    }

    /// Append `value` in [`Role::Id`]: the id of a row, patch, or package.
    #[must_use]
    pub fn id(self, value: impl Into<String>) -> Self {
        self.span(Role::Id, value)
    }

    /// Append `value` in [`Role::Metavar`]: a value or a metavar.
    #[must_use]
    pub fn metavar(self, value: impl Into<String>) -> Self {
        self.span(Role::Metavar, value)
    }

    /// Append `value` in [`Role::Muted`]: secondary information.
    #[must_use]
    pub fn muted(self, value: impl Into<String>) -> Self {
        self.span(Role::Muted, value)
    }

    /// Append `value` in [`Role::Success`].
    #[must_use]
    pub fn success(self, value: impl Into<String>) -> Self {
        self.span(Role::Success, value)
    }

    /// Append `value` in [`Role::Warning`].
    #[must_use]
    pub fn warning(self, value: impl Into<String>) -> Self {
        self.span(Role::Warning, value)
    }

    /// Append `value` in [`Role::Error`].
    #[must_use]
    pub fn error(self, value: impl Into<String>) -> Self {
        self.span(Role::Error, value)
    }

    /// Append `value` in [`Role::Strong`].
    #[must_use]
    pub fn strong(self, value: impl Into<String>) -> Self {
        self.span(Role::Strong, value)
    }

    /// Append `value` in [`Role::Emphasis`].
    #[must_use]
    pub fn emphasis(self, value: impl Into<String>) -> Self {
        self.span(Role::Emphasis, value)
    }

    /// Append a hard line break (`\\\n` in Markdown, tight newline in terminal
    /// output without starting a new paragraph).
    #[must_use]
    pub fn hard_break(mut self) -> Self {
        self.spans.push(Span::hard_break());
        self
    }

    /// Append one or more spans in `role` via [`IntoSpans`], joining
    /// collections with [`DEFAULT_SPAN_SEPARATOR`] (`", "`).
    #[must_use]
    pub fn append_spans(self, role: Role, spans: impl IntoSpans) -> Self {
        self.append_spans_with(role, spans, DEFAULT_SPAN_SEPARATOR)
    }

    /// Append one or more spans in `role` via [`IntoSpans`], joining
    /// collections with `separator`.
    #[must_use]
    pub fn append_spans_with(mut self, role: Role, spans: impl IntoSpans, separator: &str) -> Self {
        spans.push_spans(&mut self, role, separator);
        self
    }

    /// Append every span of `part` in order.
    #[must_use]
    pub fn append(self, part: impl Into<Self>) -> Self {
        self.append_inner(part.into())
    }

    fn append_inner(mut self, part: Self) -> Self {
        self.spans.extend(part.spans);
        self
    }

    /// Format `value` through [`fmt::Display`] and append it as a
    /// [`Role::Plain`] span (skipped when the formatted output is empty).
    #[must_use]
    pub fn append_display(self, value: &(impl fmt::Display + ?Sized)) -> Self {
        self.append_display_inner(&value)
    }

    fn append_display_inner(mut self, value: &dyn fmt::Display) -> Self {
        let formatted = value.to_string();
        if !formatted.is_empty() {
            self.spans.push(Span::plain(formatted));
        }
        self
    }

    /// Append every span of `part`, upgrading [`Role::Plain`] spans to `role`
    /// while preserving explicit inner roles and coalescing consecutive spans
    /// inside `part` that share the same `(role, link)`.
    #[must_use]
    pub fn append_role(self, role: Role, part: impl Into<Self>) -> Self {
        self.append_role_inner(role, part.into())
    }

    fn append_role_inner(mut self, role: Role, part: Self) -> Self {
        let start = self.spans.len();
        for mut span in part.spans {
            if span.role == Role::Plain {
                span.role = role;
            }
            if self.spans.len() > start
                && span.role != Role::LineBreak
                && let Some(prev) = self.spans.last_mut()
                && prev.role == span.role
                && prev.link == span.link
            {
                prev.text.push_str(&span.text);
                continue;
            }
            self.spans.push(span);
        }
        self
    }

    /// Append every span of `part`, attaching `link` to each span that does not
    /// already carry its own link.
    #[must_use]
    pub fn append_link(self, link: impl Borrow<Link>, part: impl Into<Self>) -> Self {
        self.append_link_inner(link.borrow(), part.into())
    }

    fn append_link_inner(mut self, target: &Link, part: Self) -> Self {
        for mut span in part.spans {
            if span.link.is_none() {
                span.link = Some(target.clone());
            }
            self.spans.push(span);
        }
        self
    }

    /// The spans, in the order they were appended.
    #[must_use]
    pub fn spans(&self) -> &[Span] {
        &self.spans
    }

    /// Whether every span is empty, or there are none. A span of spaces is not
    /// empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.spans.iter().all(|span| span.text.is_empty())
    }

    /// Concatenate every span's text with semantic roles and links dropped.
    #[must_use]
    pub fn plain_text(&self) -> String {
        let mut out = String::new();
        for span in &self.spans {
            out.push_str(&span.text);
        }
        out
    }
}

impl fmt::Display for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for span in &self.spans {
            f.write_str(&span.text)?;
        }
        Ok(())
    }
}

impl From<&str> for Text {
    fn from(value: &str) -> Self {
        Self::plain(value)
    }
}

impl From<String> for Text {
    fn from(value: String) -> Self {
        Self::plain(value)
    }
}

impl From<Cow<'_, str>> for Text {
    fn from(value: Cow<'_, str>) -> Self {
        Self::plain(value.into_owned())
    }
}

impl From<Span> for Text {
    fn from(span: Span) -> Self {
        Self { spans: vec![span] }
    }
}

impl<const N: usize> From<[Span; N]> for Text {
    fn from(spans: [Span; N]) -> Self {
        Self {
            spans: spans.into(),
        }
    }
}

impl FromIterator<Span> for Text {
    fn from_iter<I: IntoIterator<Item = Span>>(iter: I) -> Self {
        Self {
            spans: iter.into_iter().collect(),
        }
    }
}

/// A run of text in one [`Role`]. A [`Text`] holds spans, and a span is read
/// through [`Self::role`] and [`Self::text`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Span {
    role: Role,
    text: String,
    link: Option<Link>,
}

impl Span {
    /// Build a span with `role` and `text`.
    #[must_use]
    pub fn new(role: Role, text: impl Into<String>) -> Self {
        Self {
            role,
            text: text.into(),
            link: None,
        }
    }

    /// Build a [`Role::Plain`] span.
    #[must_use]
    pub fn plain(text: impl Into<String>) -> Self {
        Self::new(Role::Plain, text)
    }

    /// Build a [`Role::Code`] span (inline command, flag, or literal).
    #[must_use]
    pub fn code(text: impl Into<String>) -> Self {
        Self::new(Role::Code, text)
    }

    /// Build a [`Role::Id`] span.
    #[must_use]
    pub fn id(text: impl Into<String>) -> Self {
        Self::new(Role::Id, text)
    }

    /// Build a [`Role::Metavar`] span.
    #[must_use]
    pub fn metavar(text: impl Into<String>) -> Self {
        Self::new(Role::Metavar, text)
    }

    /// Build a [`Role::Muted`] span.
    #[must_use]
    pub fn muted(text: impl Into<String>) -> Self {
        Self::new(Role::Muted, text)
    }

    /// Build a [`Role::Strong`] span.
    #[must_use]
    pub fn strong(text: impl Into<String>) -> Self {
        Self::new(Role::Strong, text)
    }

    /// Build a [`Role::Emphasis`] span.
    #[must_use]
    pub fn emphasis(text: impl Into<String>) -> Self {
        Self::new(Role::Emphasis, text)
    }

    /// Build a hard line break span ([`Role::LineBreak`]).
    #[must_use]
    pub fn hard_break() -> Self {
        Self::new(Role::LineBreak, "\n")
    }

    /// Build a linked span with `role`, `text`, and `link`.
    #[must_use]
    pub fn linked(role: Role, text: impl Into<String>, link: Link) -> Self {
        Self {
            role,
            text: text.into(),
            link: Some(link),
        }
    }

    /// The role that tells the renderer how to style the span.
    #[must_use]
    pub const fn role(&self) -> Role {
        self.role
    }

    /// The span's text.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The link the span points to, if any.
    #[must_use]
    pub const fn link(&self) -> Option<&Link> {
        self.link.as_ref()
    }
}

impl From<&str> for Span {
    fn from(value: &str) -> Self {
        Self::plain(value)
    }
}

impl From<String> for Span {
    fn from(value: String) -> Self {
        Self::plain(value)
    }
}

/// What a [`Span`] means. A `Theme` chooses the style that draws each role.
///
/// The enum is `#[non_exhaustive]`: a `match` needs a wildcard arm.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum Role {
    /// Content with no style of its own. A heading or a typed table column
    /// gives a plain span its own role.
    #[default]
    Plain,
    /// The text of a heading, a section title, or a table header.
    Heading,
    /// A successful outcome.
    Success,
    /// A warning.
    Warning,
    /// An error.
    Error,
    /// A value or a metavar, such as `<FILE>`.
    Metavar,
    /// Secondary information that should not draw the eye.
    Muted,
    /// Inline code: a flag, command, environment variable, or literal value.
    Code,
    /// The identifier of a row, patch, or package, or other domain record.
    Id,
    /// Strong emphasis in prose (bold in terminal, `**...**` in Markdown).
    Strong,
    /// Mild emphasis in prose (italic in terminal, `*...*` in Markdown).
    Emphasis,
    /// Explicit hard line break inside a paragraph, list item, or notice
    /// (`\\\n` in Markdown, `<br>` inside pipe-table cells, tight newline in
    /// terminal output).
    LineBreak,
}
