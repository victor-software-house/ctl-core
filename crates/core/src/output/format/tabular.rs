//! What `tsv`, `csv`, and `markdown` share: one walk over a document that
//! writes into one `String`, through the [`Dialect`] each format implements,
//! and the one writer of their stream form.

#[cfg(feature = "view")]
use std::io::{self, Write as _};
use std::{mem, str};

use ctl_text::unsafe_chars::is_unsafe;

use crate::document::{
    Block, CodeBlock, Document, Fields, List, Notice, NoticeLevel, Role, Span, Table, Text,
};
#[cfg(feature = "view")]
use crate::format::{Output, RecordWriter, Sink};

#[cfg(feature = "view")]
pub(super) mod csv;
pub(super) mod markdown;
mod markdown_align;
#[cfg(feature = "view")]
pub(super) mod tsv;

/// The deepest heading level Markdown has.
const DEEPEST_HEADING: usize = 6;

/// The label and value headings of a fields block, in a format that has one.
const FIELDS_HEADER: [&str; 2] = ["field", "value"];

/// Where a cell is in its record.
#[derive(Clone, Copy)]
pub(super) struct Place {
    /// The cell's position in the record, from 0.
    pub(super) index: usize,
    /// The number of cells in the record.
    #[cfg(feature = "view")]
    pub(super) count: usize,
}

impl Place {
    #[cfg(feature = "view")]
    pub(super) const fn new(index: usize, count: usize) -> Self {
        Self { index, count }
    }

    #[cfg(not(feature = "view"))]
    pub(super) const fn new(index: usize, _count: usize) -> Self {
        Self { index }
    }
}

/// A format's rules for what the walk writes. The walk is the same for every
/// format, so it compiles once, and each format answers only where it
/// differs.
pub(super) trait Dialect {
    /// The line break of a blank line between two blocks.
    fn eol(&self) -> &'static str;

    /// One cell of a record, escaped, with the separator before it when it
    /// is not the first.
    fn cell(&self, out: &mut Buffer, at: Place, text: Source<'_>);

    /// One cell of a record with an optional column default [`Role`]. Formats
    /// that drop styling inherit the default delegation to [`Self::cell`].
    fn cell_with_role(&self, out: &mut Buffer, at: Place, text: Source<'_>, _role: Option<Role>) {
        self.cell(out, at, text);
    }

    /// The end of a record.
    fn end_record(&self, out: &mut Buffer);

    /// Whether a table with no headers still writes an empty header row.
    fn blank_header(&self) -> bool {
        false
    }

    /// Whether a fields block starts with a `field` and `value` header.
    fn fields_header(&self) -> bool {
        false
    }

    /// What follows a header row of `width` cells.
    fn after_header(&self, _out: &mut Buffer, _width: usize) {}

    /// A paragraph.
    fn paragraph(&self, _out: &mut Buffer, _text: Source<'_>) {}

    /// Verbatim text.
    fn verbatim(&self, _out: &mut Buffer, _text: Source<'_>) {}

    /// A language-tagged code block.
    fn code(&self, _out: &mut Buffer, _code: &CodeBlock) {}

    /// A bulleted or numbered list, with enclosing heading `level`.
    fn list(&self, _out: &mut Buffer, _list: &List, _level: usize) {}

    /// A heading, or a section title, at `level` (1 to 6).
    fn heading(&self, _out: &mut Buffer, _level: usize, _title: Source<'_>) {}

    /// A notice.
    fn notice(&self, _out: &mut Buffer, _notice: &Notice) {}

    /// A rule, with its title when it has one.
    fn rule(&self, _out: &mut Buffer, _title: Option<Source<'_>>) {}

    /// Write a whole non-streaming [`Table`] directly, returning `true` when
    /// handled so the walk skips row-by-row emission.
    fn write_table(&self, _table: &Table, _out: &mut Buffer) -> bool {
        false
    }

    /// Write a whole non-streaming [`Fields`] block directly, returning `true`
    /// when handled.
    fn write_fields(&self, _fields: &Fields, _out: &mut Buffer) -> bool {
        false
    }
}

/// The header row and width of the table last written.
#[cfg(feature = "view")]
struct Header {
    cells: Vec<Text>,
    width: usize,
}

/// What a stream keeps from one record to the next: the header of the table
/// it last wrote, or none, and whether it wrote anything.
#[cfg(feature = "view")]
#[derive(Default)]
struct Run {
    last: Option<Header>,
    written: bool,
}

/// The output so far, and the blank line owed before the next block's first
/// byte. A block that writes nothing leaves the debt unpaid, so it adds no
/// blank line.
pub(super) struct Buffer {
    text: String,
    blank: &'static str,
    owed: bool,
    /// Whether a table can continue the last one written. Only a stream's
    /// buffer sets it; the whole output writes every table's header.
    #[cfg(feature = "view")]
    stream: bool,
    #[cfg(feature = "view")]
    run: Run,
}

impl Buffer {
    pub(super) fn new(blank: &'static str) -> Self {
        Self {
            text: String::new(),
            blank,
            owed: false,
            #[cfg(feature = "view")]
            stream: false,
            #[cfg(feature = "view")]
            run: Run::default(),
        }
    }

    pub(super) fn into_string(self) -> String {
        self.text
    }

    /// A buffer for one record of a stream, which carries `run` over from the
    /// records before it.
    #[cfg(feature = "view")]
    fn resume(blank: &'static str, run: Run) -> Self {
        Self {
            stream: true,
            run,
            ..Self::new(blank)
        }
    }

    /// Starts a block: it owes a blank line when something was written, here
    /// or in an earlier record of the stream.
    fn block(&mut self) {
        #[cfg(feature = "view")]
        {
            self.owed = self.run.written || !self.text.is_empty();
        }
        #[cfg(not(feature = "view"))]
        {
            self.owed = !self.text.is_empty();
        }
    }

    /// Ends the current table when the block that began at byte `start` wrote
    /// something.
    #[cfg(feature = "view")]
    fn end_table_if_written(&mut self, start: usize) {
        if self.text.len() > start {
            self.run.last = None;
        }
    }

    /// Whether `table`, `width` cells wide, continues the table last written:
    /// only when this record has written nothing yet, so inside one record
    /// every table is written as the whole output writes it.
    #[cfg(feature = "view")]
    fn continues(&self, table: &Table, width: usize) -> bool {
        self.stream
            && self.text.is_empty()
            && self
                .run
                .last
                .as_ref()
                .is_some_and(|last| last.width == width && last.cells == table.headers())
    }

    fn pay(&mut self) {
        if mem::take(&mut self.owed) {
            self.text.push_str(self.blank);
        }
    }

    pub(super) fn push(&mut self, character: char) {
        self.pay();
        self.text.push(character);
    }

    pub(super) fn push_str(&mut self, text: &str) {
        self.pay();
        self.text.push_str(text);
    }

    /// Writes `character` `times` times.
    pub(super) fn repeat(&mut self, character: char, times: usize) {
        for _ in 0..times {
            self.push(character);
        }
    }

    pub(super) fn push_all(&mut self, characters: impl Iterator<Item = char>) {
        for character in characters {
            self.push(character);
        }
    }
}

/// The text of a cell or a block: a [`Text`] or a string, read as its
/// characters.
#[derive(Clone, Copy)]
pub(super) enum Source<'a> {
    Text(&'a Text),
    Str(&'a str),
}

impl<'a> Source<'a> {
    /// The characters, styling dropped. A control, a directional formatting
    /// character, and a line or paragraph separator are dropped too, except
    /// a tab, line feed, and carriage return, which each format writes in its
    /// own way.
    pub(super) fn chars(self) -> Chars<'a> {
        match self {
            Self::Text(text) => Chars {
                rest: text.spans(),
                current: "".chars(),
            },
            Self::Str(text) => Chars {
                rest: &[],
                current: text.chars(),
            },
        }
    }

    #[cfg(feature = "view")]
    pub(super) fn is_empty(self) -> bool {
        self.chars().next().is_none()
    }

    /// How many characters come before the trailing line breaks.
    pub(super) fn trimmed_length(self) -> usize {
        self.chars().enumerate().fold(0, |end, (index, character)| {
            if matches!(character, '\n' | '\r') { end } else { index + 1 }
        })
    }
}

/// The characters of a [`Source`].
#[derive(Clone)]
pub(super) struct Chars<'a> {
    rest: &'a [Span],
    current: str::Chars<'a>,
}

impl Iterator for Chars<'_> {
    type Item = char;

    fn next(&mut self) -> Option<char> {
        loop {
            match self.current.next() {
                Some(character)
                    if matches!(character, '\t' | '\n' | '\r') || !is_unsafe(character) =>
                {
                    return Some(character);
                }
                Some(_) => {}
                None => {
                    let (first, rest) = self.rest.split_first()?;
                    self.current = first.text().chars();
                    self.rest = rest;
                }
            }
        }
    }
}

/// The lowercase name of a notice's level.
pub(super) const fn level_name(level: NoticeLevel) -> &'static str {
    match level {
        NoticeLevel::Success => "success",
        NoticeLevel::Warning => "warning",
        NoticeLevel::Error => "error",
    }
}

/// `text` as it is, without its trailing line breaks, and one line feed. A
/// text that is only line breaks writes nothing.
pub(super) fn lines(out: &mut Buffer, text: Source<'_>) {
    let length = text.trimmed_length();
    if length > 0 {
        out.push_all(text.chars().take(length));
        out.push('\n');
    }
}

/// `text` on one line: trimmed, each line break a space. `None` when
/// nothing is left.
pub(super) fn inline(text: Source<'_>) -> Option<impl Iterator<Item = char> + '_> {
    let start = text.chars().take_while(|c| c.is_whitespace()).count();
    let end =
        text.chars().enumerate().fold(
            0,
            |end, (index, character)| {
                if character.is_whitespace() { end } else { index + 1 }
            },
        );
    (start < end).then(move || {
        let mut after_return = false;
        text.chars()
            .skip(start)
            .take(end - start)
            .filter_map(move |character| {
                let was_return = mem::replace(&mut after_return, character == '\r');
                match character {
                    '\n' if was_return => None,
                    '\n' | '\r' => Some(' '),
                    other => Some(other),
                }
            })
    })
}

/// Writes `output`'s document through `dialect` directly into `sink`: every
/// block in order, a section's body in place, one blank line between blocks
/// that wrote something.
#[cfg(feature = "view")]
pub(super) fn write_to(
    output: &Output<'_>,
    dialect: &dyn Dialect,
    sink: &mut Sink<'_>,
) -> io::Result<()> {
    let mut out = Buffer::new(dialect.eol());
    blocks(output.document(), 1, dialect, &mut out);
    sink.write_all(out.text.as_bytes())
}

/// The stream form of `tsv`, `csv`, and `markdown`: the writer that
/// [`Format::stream`](crate::format::Format::stream) returns for each, over
/// the format's [`Dialect`].
#[cfg(feature = "view")]
pub(super) fn stream<'s>(dialect: &'s dyn Dialect, sink: Sink<'s>) -> Box<dyn RecordWriter + 's> {
    Box::new(Stream {
        dialect,
        sink,
        run: Run::default(),
    })
}

/// Writes each record's document as the whole output writes it, and keeps the
/// header of the last table across records, so a table that goes on is only
/// its rows.
#[cfg(feature = "view")]
struct Stream<'s> {
    dialect: &'s dyn Dialect,
    sink: Sink<'s>,
    run: Run,
}

#[cfg(feature = "view")]
impl RecordWriter for Stream<'_> {
    fn record(&mut self, output: &Output<'_>) -> io::Result<()> {
        let mut out = Buffer::resume(self.dialect.eol(), mem::take(&mut self.run));
        blocks(output.document(), 1, self.dialect, &mut out);
        self.run = out.run;
        self.run.written |= !out.text.is_empty();
        self.sink.write_all(out.text.as_bytes())
    }

    fn finish(self: Box<Self>) -> io::Result<()> {
        Ok(())
    }
}

pub(super) fn blocks(document: &Document, level: usize, dialect: &dyn Dialect, out: &mut Buffer) {
    let heading = level.min(DEEPEST_HEADING);
    for block in document.blocks() {
        out.block();
        #[cfg(feature = "view")]
        let start = out.text.len();
        match block {
            Block::Heading(text) => dialect.heading(out, heading, Source::Text(text)),
            Block::Paragraph(text) => dialect.paragraph(out, Source::Text(text)),
            Block::Verbatim(text) => dialect.verbatim(out, Source::Str(text)),
            Block::Code(code) => dialect.code(out, code),
            Block::List(list) => dialect.list(out, list, level),
            Block::Fields(fields) => write_fields(fields, dialect, out),
            Block::Table(table) => write_table(table, dialect, out),
            Block::Section(section) => {
                dialect.heading(out, heading, Source::Text(section.title()));
                #[cfg(feature = "view")]
                out.end_table_if_written(start);
                blocks(section.body(), level + 1, dialect, out);
            }
            Block::Notice(notice) => dialect.notice(out, notice),
            Block::Rule(rule) => dialect.rule(out, rule.title().map(Source::Text)),
        }
        #[cfg(feature = "view")]
        if !matches!(block, Block::Table(_) | Block::Section(_)) {
            out.end_table_if_written(start);
        }
    }
}

/// One record of `cells`, padded to `width` with empty cells.
fn record(
    dialect: &dyn Dialect,
    out: &mut Buffer,
    cells: &[Text],
    width: usize,
    table_roles: Option<&Table>,
) {
    for (index, cell) in cells.iter().enumerate() {
        let role = table_roles.and_then(|table| table.cell_role_for(index));
        dialect.cell_with_role(out, Place::new(index, width), Source::Text(cell), role);
    }
    for index in cells.len()..width {
        dialect.cell(out, Place::new(index, width), Source::Str(""));
    }
    dialect.end_record(out);
}

/// One record of two cells.
fn pair(dialect: &dyn Dialect, out: &mut Buffer, left: Source<'_>, right: Source<'_>) {
    dialect.cell(out, Place::new(0, 2), left);
    dialect.cell(out, Place::new(1, 2), right);
    dialect.end_record(out);
}

fn write_fields(fields: &Fields, dialect: &dyn Dialect, out: &mut Buffer) {
    #[cfg(feature = "view")]
    let streaming = out.stream;
    #[cfg(not(feature = "view"))]
    let streaming = false;
    if !streaming && dialect.write_fields(fields, out) {
        return;
    }
    if dialect.fields_header() {
        let [label, value] = FIELDS_HEADER;
        pair(dialect, out, Source::Str(label), Source::Str(value));
        dialect.after_header(out, 2);
    }
    for (label, value) in fields.rows() {
        pair(dialect, out, Source::Text(label), Source::Text(value));
    }
}

/// A table is as wide as its longest row or its header row, and a table with
/// no columns writes nothing. In a stream, the first table of a record, with
/// the header and width of the last one written, is only its rows, with no
/// blank line before them.
fn write_table(table: &Table, dialect: &dyn Dialect, out: &mut Buffer) {
    let width = table.width();
    if width == 0 {
        return;
    }
    #[cfg(feature = "view")]
    let streaming = out.stream;
    #[cfg(not(feature = "view"))]
    let streaming = false;
    if !streaming && dialect.write_table(table, out) {
        return;
    }
    #[cfg(feature = "view")]
    let continues = out.continues(table, width);
    #[cfg(not(feature = "view"))]
    let continues = false;
    if continues {
        out.owed = false;
    } else {
        if !table.headers().is_empty() || dialect.blank_header() {
            record(dialect, out, table.headers(), width, None);
            dialect.after_header(out, width);
        }
        #[cfg(feature = "view")]
        if out.stream {
            out.run.last = Some(Header {
                cells: table.headers().to_vec(),
                width,
            });
        }
    }
    for row in table.rows() {
        record(dialect, out, row, width, Some(table));
    }
}
