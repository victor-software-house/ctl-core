//! Structured bulleted and numbered list blocks for
//! [`Document`](super::Document).

use super::{Block, CodeBlock, Document, Notice, Table, Text};

/// Whether a [`List`] uses bullet markers or sequential numbers.
///
/// The set is closed because a semantic list is either unordered bullets or
/// ordered numbers.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum ListMarker {
    /// Unordered bullet entries (`·` in pretty output, `- ` in Markdown).
    #[default]
    Bullets,
    /// One-based numbered entries (`1. `, `2. `, ...).
    Numbered,
}

/// One entry inside a [`List`]: primary inline [`Text`] plus optional nested
/// continuation blocks (such as a sub-list, code block, or follow-up
/// paragraph).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ListEntry {
    text: Text,
    body: Document,
}

impl ListEntry {
    /// Build a list entry with primary inline `text` and no nested blocks.
    #[must_use]
    pub fn new(text: impl Into<Text>) -> Self {
        Self {
            text: text.into(),
            body: Document::new(),
        }
    }

    /// Attach a nested block indented under this entry.
    #[must_use]
    pub fn block(mut self, block: impl Into<Block>) -> Self {
        self.body = self.body.block(block);
        self
    }

    /// Attach a continuation paragraph indented under this entry.
    #[must_use]
    pub fn paragraph(self, text: impl Into<Text>) -> Self {
        self.block(Block::Paragraph(text.into()))
    }

    /// Attach a tagged [`CodeBlock`] indented under this entry.
    #[must_use]
    pub fn code_block(self, language: impl Into<String>, source: impl Into<String>) -> Self {
        self.block(CodeBlock::new(language, source))
    }

    /// Attach a [`CodeBlock`] indented under this entry.
    #[must_use]
    pub fn code(self, code: CodeBlock) -> Self {
        self.block(code)
    }

    /// Attach a nested [`List`] indented under this entry.
    #[must_use]
    pub fn list(self, list: List) -> Self {
        self.block(list)
    }

    /// Attach a nested bullet list indented under this entry.
    #[must_use]
    pub fn bullets(self, entries: impl IntoIterator<Item = impl Into<Self>>) -> Self {
        self.list(List::bullets().with_entries(entries))
    }

    /// Attach a nested numbered list indented under this entry.
    #[must_use]
    pub fn numbered(self, entries: impl IntoIterator<Item = impl Into<Self>>) -> Self {
        self.list(List::numbered().with_entries(entries))
    }

    /// Attach a nested [`Table`] indented under this entry.
    #[must_use]
    pub fn table(self, table: impl Into<Table>) -> Self {
        self.block(table.into())
    }

    /// Attach a nested [`Notice`] indented under this entry.
    #[must_use]
    pub fn notice(self, notice: Notice) -> Self {
        self.block(notice)
    }

    /// Append every block of `doc` as nested continuation blocks under this
    /// entry.
    #[must_use]
    pub fn nested(mut self, doc: impl Into<Document>) -> Self {
        self.body = self.body.extend(doc);
        self
    }

    /// Primary inline text of the entry.
    #[must_use]
    pub const fn text(&self) -> &Text {
        &self.text
    }

    /// Optional nested continuation blocks indented under this entry.
    #[must_use]
    pub const fn body(&self) -> &Document {
        &self.body
    }
}

impl From<&str> for ListEntry {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

impl From<String> for ListEntry {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

impl From<Text> for ListEntry {
    fn from(value: Text) -> Self {
        Self::new(value)
    }
}

/// An ordered or unordered list of [`ListEntry`] entries.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct List {
    marker: ListMarker,
    entries: Vec<ListEntry>,
}

impl List {
    /// Start an unordered bullet list.
    #[must_use]
    pub const fn bullets() -> Self {
        Self {
            marker: ListMarker::Bullets,
            entries: Vec::new(),
        }
    }

    /// Start a numbered list.
    #[must_use]
    pub const fn numbered() -> Self {
        Self {
            marker: ListMarker::Numbered,
            entries: Vec::new(),
        }
    }

    /// Build a bulleted list directly from `entries`.
    #[must_use]
    pub fn from_bullets(entries: impl IntoIterator<Item = impl Into<ListEntry>>) -> Self {
        Self::bullets().with_entries(entries)
    }

    /// Build a numbered list directly from `entries`.
    #[must_use]
    pub fn from_numbered(entries: impl IntoIterator<Item = impl Into<ListEntry>>) -> Self {
        Self::numbered().with_entries(entries)
    }

    /// Append one entry to the list.
    #[must_use]
    pub fn entry(mut self, entry: impl Into<ListEntry>) -> Self {
        self.entries.push(entry.into());
        self
    }

    /// Append every entry yielded by `entries`.
    #[must_use]
    pub fn with_entries(mut self, entries: impl IntoIterator<Item = impl Into<ListEntry>>) -> Self {
        self.entries.extend(entries.into_iter().map(Into::into));
        self
    }

    /// Whether this list uses bullets or sequential numbers.
    #[must_use]
    pub const fn marker(&self) -> ListMarker {
        self.marker
    }

    /// The entries, in the order appended.
    #[must_use]
    pub fn entries(&self) -> &[ListEntry] {
        &self.entries
    }

    /// Whether the list has no entries.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}
