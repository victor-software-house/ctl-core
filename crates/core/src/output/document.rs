//! The semantic document a command's human output is built from.
//!
//! A [`Document`] is an ordered list of [`Block`]s: headings, paragraphs,
//! [`List`]s, [`CodeBlock`]s, [`Fields`], [`Table`]s, [`Section`]s,
//! [`Notice`]s, rules, and verbatim text. Text inside a block is a [`Text`] of
//! [`Span`]s, and each span has a [`Role`] that says what it means, not how it
//! looks.
//!
//! The types hold no borders, widths, colours, or streams. The renderer lays
//! a document out and a `Theme` turns each role into a style, while `markdown`
//! projects the exact same document into GFM Markdown. Enable the `document`
//! feature to build documents without any layout or terminal engine.
//!
//! A span can also point to a [`Link`]. The pretty output writes it as a
//! hyperlink where the terminal shows one, `markdown` writes `[label](url)`,
//! and tabular formats (`tsv`, `csv`) print the text alone.
//!
//! ```
//! use ctl_core::document::{Column, Document, Fields, Notice, NoticeLevel, Table};
//!
//! let document = Document::new()
//!     .heading("Queue")
//!     .fields(Fields::new().row("pending", "2"))
//!     .table(Table::new([Column::id("id"), Column::text("title")]).row(("A-1", "Ship")))
//!     .notice(Notice::new(NoticeLevel::Warning, "one row is stale"));
//! assert_eq!(document.blocks().len(), 4);
//! ```
//!
//! Compile-time checks reject mismatched table row arity, unsafe static URLs,
//! and unsupported `IntoSpans` types before a binary links:
//!
//! ```compile_fail
//! use ctl_core::doc;
//!
//! let _bad = doc! {
//!     table {
//!         head { "A", "B" }
//!         row { "only-one" }
//!     }
//! };
//! ```
//!
//! ```compile_fail
//! use ctl_core::text;
//!
//! let _bad = text! { link("javascript:alert(1)", "bad") };
//! ```
//!
//! ```compile_fail
//! use ctl_core::text;
//!
//! let _bad = text! { code(42_u32) };
//! ```

pub use ctl_text::{Link, LinkError};

mod code;
#[doc(hidden)]
pub mod dsl;
mod list;
mod table;
#[cfg(test)]
mod tests;
mod text;

pub use code::CodeBlock;
pub use ctl_macros::{doc, text};
pub use list::{List, ListEntry, ListMarker};
pub use table::{CellLineLimit, Column, IntoRow, Stacked, Table, TableBuilder, TableFit};
pub use text::{DEFAULT_SPAN_SEPARATOR, IntoSpans, Role, Span, Text};

pub use crate::format::{MarkdownOptions, MarkdownTableStyle};

/// An ordered list of blocks that make up a command's human output.
///
/// Every builder method takes `self` and returns it, so a document reads as
/// one chain. A command's `Present` implementation returns one, a [`Section`]
/// nests one as its body, and a [`ListEntry`] can carry one for indented
/// continuation blocks.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Document {
    blocks: Vec<Block>,
}

impl Document {
    /// Start an empty document.
    #[must_use]
    pub const fn new() -> Self {
        Self { blocks: Vec::new() }
    }

    /// Append any value that converts into a [`Block`], such as a [`List`],
    /// [`CodeBlock`], [`Fields`], [`Table`], [`TableBuilder`], [`Section`],
    /// [`Notice`], or [`Rule`].
    #[must_use]
    pub fn block(mut self, block: impl Into<Block>) -> Self {
        self.blocks.push(block.into());
        self
    }

    /// Append every block of `other` (accepting a [`Document`] or any single
    /// block type via [`Into<Document>`]).
    #[must_use]
    pub fn extend(mut self, other: impl Into<Self>) -> Self {
        self.blocks.extend(other.into().blocks);
        self
    }

    /// Append a heading. It is styled with [`Role::Heading`] and wraps to the
    /// width.
    #[must_use]
    pub fn heading(self, value: impl Into<Text>) -> Self {
        self.block(Block::Heading(value.into()))
    }

    /// Append prose that wraps to the width. Spans keep their roles.
    #[must_use]
    pub fn paragraph(self, value: impl Into<Text>) -> Self {
        self.block(Block::Paragraph(value.into()))
    }

    /// Append preformatted text that is never wrapped or styled.
    ///
    /// See [`Block::Verbatim`] for the characters the renderer removes.
    #[must_use]
    pub fn verbatim(self, value: impl Into<String>) -> Self {
        self.block(Block::Verbatim(value.into()))
    }

    /// Append a language-tagged [`CodeBlock`].
    #[must_use]
    pub fn code_block(self, language: impl Into<String>, source: impl Into<String>) -> Self {
        self.block(CodeBlock::new(language, source))
    }

    /// Append a prebuilt [`CodeBlock`].
    #[must_use]
    pub fn code(self, code: CodeBlock) -> Self {
        self.block(code)
    }

    /// Append a [`List`] (bulleted or numbered).
    #[must_use]
    pub fn list(self, list: List) -> Self {
        self.block(list)
    }

    /// Append a flat bulleted list from `entries`.
    #[must_use]
    pub fn bullets(self, entries: impl IntoIterator<Item = impl Into<ListEntry>>) -> Self {
        self.list(List::bullets().with_entries(entries))
    }

    /// Append a flat numbered list from `entries`.
    #[must_use]
    pub fn numbered(self, entries: impl IntoIterator<Item = impl Into<ListEntry>>) -> Self {
        self.list(List::numbered().with_entries(entries))
    }

    /// Append a record of label and value rows.
    #[must_use]
    pub fn fields(self, fields: Fields) -> Self {
        self.block(fields)
    }

    /// Append a table. Accepts either a compile-time-checked [`TableBuilder`]
    /// or a dynamically built [`Table`].
    #[must_use]
    pub fn table(self, table: impl Into<Table>) -> Self {
        self.block(table.into())
    }

    /// Append a section: a heading directly over a nested document.
    #[must_use]
    pub fn section(self, section: Section) -> Self {
        self.block(section)
    }

    /// Append a notice: a level label, an optional code, and a message.
    #[must_use]
    pub fn notice(self, notice: Notice) -> Self {
        self.block(notice)
    }

    /// Append a horizontal rule across the width. A `title` is drawn in the
    /// rule with [`Role::Heading`].
    #[must_use]
    pub fn rule(self, title: Option<Text>) -> Self {
        self.block(Rule { title })
    }

    /// Whether the document has no blocks. A document of blocks that draw
    /// nothing, such as an empty paragraph, is not empty but renders no lines.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// The blocks, in the order they were appended.
    #[must_use]
    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    /// The blocks, moved out of the document.
    #[cfg(feature = "view")]
    pub(crate) fn into_blocks(self) -> Vec<Block> {
        self.blocks
    }
}

/// One block of a [`Document`].
///
/// Each variant has a builder method on [`Document`] that wraps it. The enum
/// is the read side: a custom renderer matches on it.
///
/// A new block, such as a panel, can join the set in a minor release. So a
/// match on it outside ctl-core ends with a wildcard arm.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Block {
    /// A heading, drawn in [`Role::Heading`].
    Heading(Text),
    /// Prose that wraps to the width.
    Paragraph(Text),
    /// Preformatted text whose line breaks survive rendering.
    ///
    /// The renderer removes terminal control characters, bidirectional
    /// controls, and the Unicode line separators U+2028 and U+2029, but keeps
    /// newlines and tabs. It strips newlines from the end, and expands a tab
    /// to the next multiple of 8 cells. Other Unicode formatting characters
    /// stay.
    Verbatim(String),
    /// A source-code block with an optional language identifier.
    Code(CodeBlock),
    /// A bulleted or numbered list, with optional indented nested blocks per
    /// item.
    List(List),
    /// A record of label and value rows.
    Fields(Fields),
    /// A table, with or without a header row.
    Table(Table),
    /// A heading over a nested document.
    Section(Section),
    /// A level label with an optional code and a message.
    Notice(Notice),
    /// A horizontal rule, optionally titled.
    Rule(Rule),
}

impl From<CodeBlock> for Block {
    fn from(value: CodeBlock) -> Self {
        Self::Code(value)
    }
}

impl From<List> for Block {
    fn from(value: List) -> Self {
        Self::List(value)
    }
}

impl From<Fields> for Block {
    fn from(value: Fields) -> Self {
        Self::Fields(value)
    }
}

impl From<Table> for Block {
    fn from(value: Table) -> Self {
        Self::Table(value)
    }
}

impl From<Section> for Block {
    fn from(value: Section) -> Self {
        Self::Section(value)
    }
}

impl From<Notice> for Block {
    fn from(value: Notice) -> Self {
        Self::Notice(value)
    }
}

impl From<Rule> for Block {
    fn from(value: Rule) -> Self {
        Self::Rule(value)
    }
}

impl From<Block> for Document {
    fn from(block: Block) -> Self {
        Self::new().block(block)
    }
}

impl From<CodeBlock> for Document {
    fn from(value: CodeBlock) -> Self {
        Self::new().code(value)
    }
}

impl From<List> for Document {
    fn from(value: List) -> Self {
        Self::new().list(value)
    }
}

impl From<Fields> for Document {
    fn from(value: Fields) -> Self {
        Self::new().fields(value)
    }
}

impl From<Table> for Document {
    fn from(value: Table) -> Self {
        Self::new().table(value)
    }
}

impl<const N: usize> From<TableBuilder<N>> for Document {
    fn from(value: TableBuilder<N>) -> Self {
        Self::new().table(value)
    }
}

impl From<Section> for Document {
    fn from(value: Section) -> Self {
        Self::new().section(value)
    }
}

impl From<Notice> for Document {
    fn from(value: Notice) -> Self {
        Self::new().notice(value)
    }
}

impl From<Rule> for Document {
    fn from(value: Rule) -> Self {
        Self::new().block(value)
    }
}

/// A record: label and value rows, aligned by the renderer.
///
/// The record style (boxed, keys right, or keys left) comes from the render
/// options.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Fields {
    rows: Vec<(Text, Text)>,
}

impl Fields {
    /// Start a record with no rows.
    #[must_use]
    pub const fn new() -> Self {
        Self { rows: Vec::new() }
    }

    /// Append a row. In pretty output, a plain `label` renders in
    /// [`Role::Code`]; `value` keeps the roles it has.
    #[must_use]
    pub fn row(mut self, label: impl Into<String>, value: impl Into<Text>) -> Self {
        self.rows.push((Text::plain(label), value.into()));
        self
    }

    /// Append a row whose `label` is composed text, for a label that is not a
    /// single plain string.
    #[must_use]
    pub fn text_row(mut self, label: impl Into<Text>, value: impl Into<Text>) -> Self {
        self.rows.push((label.into(), value.into()));
        self
    }

    /// The label and value of each row, in the order appended.
    #[must_use]
    pub fn rows(&self) -> &[(Text, Text)] {
        &self.rows
    }

    /// Whether the record has no rows.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

/// A heading over a nested [`Document`].
///
/// The heading sits directly over the body with no blank line and no indent.
/// A table in the body then lines up with the tables of the outer document.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Section {
    title: Text,
    body: Document,
}

impl Section {
    /// Build a section from its `title` and `body` (a [`Document`] or any
    /// single block such as a [`Table`], [`List`], or [`CodeBlock`]).
    #[must_use]
    pub fn new(title: impl Into<Text>, body: impl Into<Document>) -> Self {
        Self {
            title: title.into(),
            body: body.into(),
        }
    }

    /// The heading text.
    #[must_use]
    pub const fn title(&self) -> &Text {
        &self.title
    }

    /// The nested document under the heading.
    #[must_use]
    pub const fn body(&self) -> &Document {
        &self.body
    }
}

/// A one-line message with a level label, such as `warning`, and an optional
/// code.
///
/// The renderer draws the label, then the code if there is one, then the
/// message, separated by ` · `.
///
/// ```
/// use ctl_core::document::{Notice, NoticeLevel};
///
/// let notice = Notice::new(NoticeLevel::Error, "no such row").code("not-found");
/// assert_eq!(notice.code_str(), Some("not-found"));
/// ```
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Notice {
    level: NoticeLevel,
    code: Option<String>,
    message: Text,
}

impl Notice {
    /// Build a notice of `level` with no code.
    #[must_use]
    pub fn new(level: NoticeLevel, message: impl Into<Text>) -> Self {
        Self {
            level,
            code: None,
            message: message.into(),
        }
    }

    /// Attach a short code that stays the same for the same kind of notice, so
    /// a reader can search for it.
    #[must_use]
    pub fn code(mut self, code: impl Into<String>) -> Self {
        self.code = Some(code.into());
        self
    }

    /// The severity, which picks the label and its style.
    #[must_use]
    pub const fn level(&self) -> NoticeLevel {
        self.level
    }

    /// The code set by [`Self::code`], if any.
    #[must_use]
    pub fn code_str(&self) -> Option<&str> {
        self.code.as_deref()
    }

    /// The message text.
    #[must_use]
    pub const fn message(&self) -> &Text {
        &self.message
    }
}

/// The severity of a [`Notice`]. It picks the label (`success`, `warning`, or
/// `error`) and the style of the label.
///
/// A level can join the set in a minor release, so a match on it outside
/// ctl-core ends with a wildcard arm.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum NoticeLevel {
    /// A successful outcome.
    Success,
    /// A warning that does not fail the command.
    Warning,
    /// A failed outcome.
    Error,
}

/// A horizontal rule across the width, optionally titled.
///
/// Build one with [`Document::rule`]. This type is the read side.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Rule {
    title: Option<Text>,
}

impl Rule {
    /// The title drawn in the rule, if any.
    #[must_use]
    pub const fn title(&self) -> Option<&Text> {
        self.title.as_ref()
    }
}
