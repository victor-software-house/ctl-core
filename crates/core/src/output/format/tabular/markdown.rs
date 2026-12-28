#[cfg(feature = "view")]
use std::io;
#[cfg(all(feature = "view", feature = "diagnostics"))]
use std::io::Write as _;
use std::mem;

use ctl_text::{StrExt, unsafe_chars::is_unsafe};
use indoc::indoc;

#[cfg(feature = "view")]
use crate::format::{Format, FormatName, MARKDOWN_ABOUT, Output, RecordWriter, Sink};
use crate::{
    document::{
        Block, CodeBlock, Document, Fields, List, ListMarker, Notice, Role, Span, Table, Text,
    },
    format::tabular::{
        self, Buffer, Dialect, Place, Source,
        markdown_align::{write_aligned_fields, write_aligned_table},
    },
};
#[cfg(all(feature = "view", feature = "diagnostics"))]
use crate::{format::interface::write_default_error, model::ErrorBody};

/// Pipe-table formatting style for GFM Markdown projection.
///
/// Closed set: pipe tables are either compact single-space rows or padded so
/// vertical column dividers align deterministically.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum MarkdownTableStyle {
    /// Compact single-space pipe cells with `---` dividers (the default).
    #[default]
    Compact,
    /// Pad every column to its widest rendered cell so column pipes align
    /// vertically, using `---:` for right-aligned numeric columns.
    Aligned,
}

/// Configuration for GFM Markdown projection via [`Document::to_markdown_with`]
/// (and [`Markdown::with_options`] when the `view` feature is enabled).
#[cfg_attr(
    not(feature = "view"),
    doc = "",
    doc = "[`Markdown::with_options`]: crate#cargo-features"
)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct MarkdownOptions {
    /// How pipe tables and [`Fields`] tables are formatted.
    pub table_style: MarkdownTableStyle,
}

impl MarkdownOptions {
    /// Default compact GFM Markdown options.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            table_style: MarkdownTableStyle::Compact,
        }
    }

    /// Select the pipe-table formatting style.
    #[must_use]
    pub const fn table_style(mut self, style: MarkdownTableStyle) -> Self {
        self.table_style = style;
        self
    }

    /// Pad pipe tables and [`Fields`] tables so column dividers align
    /// vertically.
    #[must_use]
    pub const fn aligned_tables(self) -> Self {
        self.table_style(MarkdownTableStyle::Aligned)
    }
}

/// The `markdown` format: the result's document as GFM Markdown.
///
/// Every semantic block and inline role projects directly into Markdown:
///
/// - A table is a pipe table whose typed [`Role::Code`] columns wrap non-empty
///   plain cells in backticks.
/// - Fields are a two-column pipe table headed `field` and `value`.
/// - Inline [`Role::Code`] renders as `` `...` ``, [`Role::Strong`] as
///   `**...**`, [`Role::Emphasis`] as `*...*`, and linked spans as
///   `[label](url)`.
/// - A [`CodeBlock`] renders as a backtick fence carrying its language tag,
///   auto-sized past any internal backtick run; [`Block::Verbatim`] renders as
///   an untagged fence.
/// - A [`List`] renders `- ` bullets or `1. ` numbered items, with nested
///   continuation blocks indented under their owning item.
/// - A [`Notice`] renders as `> **level**: message`, with `(code)` after the
///   level when present.
/// - Headings nest automatically inside [`Section`](crate::document::Section)
///   blocks up to level 6.
///
/// It is a machine format, so it never writes ANSI styling. Its error form is
/// the default, `{bin}: {message}`.
#[cfg(feature = "view")]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Markdown {
    options: MarkdownOptions,
}

#[cfg(feature = "view")]
impl Markdown {
    /// Build the default compact `markdown` format.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            options: MarkdownOptions::new(),
        }
    }

    /// Build a `markdown` format with column-aligned pipe tables.
    #[must_use]
    pub const fn aligned() -> Self {
        Self::with_options(MarkdownOptions::new().aligned_tables())
    }

    /// Build a `markdown` format with explicit [`MarkdownOptions`].
    #[must_use]
    pub const fn with_options(options: MarkdownOptions) -> Self {
        Self { options }
    }

    /// Configured [`MarkdownOptions`].
    #[must_use]
    pub const fn options(self) -> MarkdownOptions {
        self.options
    }
}

/// The built-in `markdown` format, ready to register or to give
/// [`View::new`](crate::view::View::new).
#[cfg(feature = "view")]
pub static MARKDOWN: Markdown = Markdown::new();

/// Built-in `markdown` format configured with vertically aligned pipe tables.
#[cfg(feature = "view")]
pub static MARKDOWN_ALIGNED: Markdown = Markdown::aligned();

/// Built-in compact `markdown` format used by
/// [`Formats::builtin`](crate::format::Formats::builtin) so binaries that never
/// enable aligned pipe tables pay zero code size for the alignment pass.
#[cfg(feature = "view")]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct CompactMarkdown;

#[cfg(feature = "view")]
pub(crate) static COMPACT_MARKDOWN: CompactMarkdown = CompactMarkdown;

#[derive(Clone, Copy, Debug)]
struct MarkdownDialect<const ALIGNED: bool>;

/// The fewest backticks a fenced code block has.
const SHORTEST_FENCE: usize = 3;

/// Render `document` directly into a GFM Markdown `String` without ANSI
/// escapes using `options`.
pub(crate) fn render_document(document: &Document, options: MarkdownOptions) -> String {
    match options.table_style {
        MarkdownTableStyle::Compact => {
            let dialect = MarkdownDialect::<false>;
            let mut out = Buffer::new(dialect.eol());
            tabular::blocks(document, 1, &dialect, &mut out);
            out.into_string()
        }
        MarkdownTableStyle::Aligned => {
            let dialect = MarkdownDialect::<true>;
            let mut out = Buffer::new(dialect.eol());
            tabular::blocks(document, 1, &dialect, &mut out);
            out.into_string()
        }
    }
}

impl Text {
    /// Project this semantic inline text directly into deterministic GFM
    /// Markdown without ANSI escape sequences.
    #[must_use]
    pub fn to_markdown(&self) -> String {
        let mut out = Buffer::new("\n");
        write_rich_text(&mut out, self, None, CellEscaping::Plain);
        out.into_string()
    }
}

impl Document {
    /// Project this semantic document directly into deterministic GFM Markdown
    /// without ANSI escape sequences.
    #[must_use]
    pub fn to_markdown(&self) -> String {
        let dialect = MarkdownDialect::<false>;
        let mut out = Buffer::new(dialect.eol());
        tabular::blocks(self, 1, &dialect, &mut out);
        out.into_string()
    }

    /// Project this semantic document into deterministic GFM Markdown using
    /// explicit [`MarkdownOptions`] (for example, vertically aligned pipe
    /// tables).
    #[must_use]
    pub fn to_markdown_with(&self, options: MarkdownOptions) -> String {
        render_document(self, options)
    }
}

/// Render a single table cell to its escaped GFM Markdown string.
pub(super) fn render_table_cell(text: Source<'_>, role: Option<Role>) -> String {
    let mut out = Buffer::new("\n");
    match text {
        Source::Text(rich) => write_rich_text(&mut out, rich, role, CellEscaping::TableCell),
        Source::Str(plain) => escape_cell_chars(&mut out, safe_chars(plain)),
    }
    out.into_string()
}

/// Write `text` with table-cell escaping. A carriage return and line feed
/// together are one line break.
fn escape_cell_chars(out: &mut Buffer, chars: impl Iterator<Item = char>) {
    let mut after_return = false;
    for character in chars {
        let was_return = mem::replace(&mut after_return, character == '\r');
        match character {
            '\\' => out.push_str("\\\\"),
            '|' => out.push_str("\\|"),
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '\n' if was_return => {}
            '\n' | '\r' => out.push_str("<br>"),
            other => out.push(other),
        }
    }
}

/// Filter unsafe control/bidi characters from a single span string, keeping
/// tabs and line breaks for the enclosing context to normalize.
fn safe_chars(text: &str) -> impl Iterator<Item = char> + '_ {
    text.chars()
        .filter(|character| matches!(character, '\t' | '\n' | '\r') || !is_unsafe(*character))
}

/// Context controlling inline Markdown escaping.
#[derive(Clone, Copy, Eq, PartialEq)]
enum CellEscaping {
    Plain,
    TableCell,
    Heading,
}

/// Write an inline code span delimited by a backtick run longer than any run
/// inside `raw`.
fn write_inline_code(out: &mut Buffer, raw: &str, escaping: CellEscaping) {
    let cleaned: String = safe_chars(raw).collect();
    if cleaned.is_empty() {
        return;
    }
    let mut run = 0usize;
    let mut longest = 0usize;
    for character in cleaned.chars() {
        run = if character == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    let ticks = longest + 1;
    let needs_pad = cleaned.starts_with('`')
        || cleaned.ends_with('`')
        || (cleaned.starts_with(' ') && cleaned.ends_with(' ') && !cleaned.is_blank());
    out.repeat('`', ticks);
    if needs_pad {
        out.push(' ');
    }
    match escaping {
        CellEscaping::TableCell => {
            let mut after_return = false;
            for character in cleaned.chars() {
                let was_return = mem::replace(&mut after_return, character == '\r');
                match character {
                    '|' => out.push_str("\\|"),
                    '\n' if was_return => {}
                    '\n' | '\r' => out.push(' '),
                    other => out.push(other),
                }
            }
        }
        CellEscaping::Plain | CellEscaping::Heading => out.push_str(&cleaned),
    }
    if needs_pad {
        out.push(' ');
    }
    out.repeat('`', ticks);
}

/// Write one semantic [`Span`] in Markdown, respecting `default_role` for plain
/// spans and `escaping` inside pipe tables.
fn write_span(out: &mut Buffer, span: &Span, default_role: Option<Role>, escaping: CellEscaping) {
    if span.role() == Role::LineBreak {
        match escaping {
            CellEscaping::Plain => out.push_str("\\\n"),
            CellEscaping::TableCell => out.push_str("<br>"),
            CellEscaping::Heading => out.push(' '),
        }
        return;
    }
    let role = match (span.role(), default_role) {
        (Role::Plain, Some(default)) => default,
        (role, _) => role,
    };
    let mut inner = Buffer::new("\n");
    match role {
        Role::LineBreak => {
            match escaping {
                CellEscaping::Plain => out.push_str("\\\n"),
                CellEscaping::TableCell => out.push_str("<br>"),
                CellEscaping::Heading => out.push(' '),
            }
            return;
        }
        Role::Code => write_inline_code(&mut inner, span.text(), escaping),
        Role::Strong => {
            let cleaned: String = safe_chars(span.text()).collect();
            if !cleaned.is_empty() {
                inner.push_str("**");
                match escaping {
                    CellEscaping::TableCell => escape_cell_chars(&mut inner, cleaned.chars()),
                    CellEscaping::Plain | CellEscaping::Heading => inner.push_str(&cleaned),
                }
                inner.push_str("**");
            }
        }
        Role::Emphasis => {
            let cleaned: String = safe_chars(span.text()).collect();
            if !cleaned.is_empty() {
                inner.push('*');
                match escaping {
                    CellEscaping::TableCell => escape_cell_chars(&mut inner, cleaned.chars()),
                    CellEscaping::Plain | CellEscaping::Heading => inner.push_str(&cleaned),
                }
                inner.push('*');
            }
        }
        Role::Plain
        | Role::Heading
        | Role::Success
        | Role::Warning
        | Role::Error
        | Role::Metavar
        | Role::Muted
        | Role::Id => match escaping {
            CellEscaping::TableCell => escape_cell_chars(&mut inner, safe_chars(span.text())),
            CellEscaping::Plain | CellEscaping::Heading => inner.push_all(safe_chars(span.text())),
        },
    }
    let rendered = inner.into_string();
    if let Some(link) = span.link() {
        let dest = link.as_str();
        let angle = dest
            .chars()
            .any(|ch| ch.is_whitespace() || matches!(ch, '(' | ')' | '<' | '>'));
        out.push('[');
        out.push_str(&rendered);
        out.push_str(if angle { "](<" } else { "](" });
        for character in dest.chars() {
            match character {
                '|' if escaping == CellEscaping::TableCell => out.push_str("\\|"),
                '<' if angle => out.push_str("%3C"),
                '>' if angle => out.push_str("%3E"),
                other => out.push(other),
            }
        }
        out.push_str(if angle { ">)" } else { ")" });
    } else {
        out.push_str(&rendered);
    }
}

/// Write a rich [`Text`] block with optional default [`Role`] and table-cell
/// escaping.
fn write_rich_text(
    out: &mut Buffer,
    text: &Text,
    default_role: Option<Role>,
    escaping: CellEscaping,
) {
    for span in text.spans() {
        write_span(out, span, default_role, escaping);
    }
}

/// `text` in a fence longer than any run of backticks in it, with an optional
/// language info string.
fn fenced(out: &mut Buffer, language: Option<&str>, text: Source<'_>) {
    let length = text.trimmed_length();
    if length == 0 {
        return;
    }
    let mut run = 0usize;
    let mut longest = 0usize;
    for character in text.chars().take(length) {
        run = if character == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    let fence = (longest + 1).max(SHORTEST_FENCE);
    out.repeat('`', fence);
    if let Some(lang) = language {
        let trimmed = lang.trim();
        if !trimmed.is_empty() {
            out.push_str(trimmed);
        }
    }
    out.push('\n');
    out.push_all(text.chars().take(length));
    out.push('\n');
    out.repeat('`', fence);
    out.push('\n');
}

/// Render inline heading text onto one trimmed line while preserving semantic
/// inline roles (`Role::Code`, etc.).
fn inline_heading(source: Source<'_>) -> Option<String> {
    let mut raw = Buffer::new("\n");
    match source {
        Source::Text(text) => write_rich_text(&mut raw, text, None, CellEscaping::Heading),
        Source::Str(text) => raw.push_all(safe_chars(text)),
    }
    let rendered = raw.into_string();
    let trimmed = rendered.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut collapsed = String::with_capacity(trimmed.len());
    let mut after_return = false;
    for character in trimmed.chars() {
        let was_return = mem::replace(&mut after_return, character == '\r');
        match character {
            '\n' if was_return => {}
            '\n' | '\r' => collapsed.push(' '),
            other => collapsed.push(other),
        }
    }
    Some(collapsed)
}

impl<const ALIGNED: bool> Dialect for MarkdownDialect<ALIGNED> {
    fn eol(&self) -> &'static str {
        "\n"
    }

    fn cell(&self, out: &mut Buffer, at: Place, text: Source<'_>) {
        self.cell_with_role(out, at, text, None);
    }

    fn cell_with_role(&self, out: &mut Buffer, at: Place, text: Source<'_>, role: Option<Role>) {
        if at.index == 0 {
            out.push('|');
        }
        out.push(' ');
        match text {
            Source::Text(rich) => write_rich_text(out, rich, role, CellEscaping::TableCell),
            Source::Str(plain) => escape_cell_chars(out, safe_chars(plain)),
        }
        out.push_str(" |");
    }

    fn end_record(&self, out: &mut Buffer) {
        out.push('\n');
    }

    fn blank_header(&self) -> bool {
        true
    }

    fn fields_header(&self) -> bool {
        true
    }

    fn after_header(&self, out: &mut Buffer, width: usize) {
        for index in 0..width {
            self.cell(out, Place::new(index, width), Source::Str("---"));
        }
        self.end_record(out);
    }

    fn paragraph(&self, out: &mut Buffer, text: Source<'_>) {
        match text {
            Source::Text(rich) => {
                let mut rendered = Buffer::new("\n");
                write_rich_text(&mut rendered, rich, None, CellEscaping::Plain);
                let body = rendered.into_string();
                let trimmed = body.trim_end_matches(['\n', '\r']);
                if !trimmed.is_empty() {
                    out.push_str(trimmed);
                    out.push('\n');
                }
            }
            Source::Str(_) => tabular::lines(out, text),
        }
    }

    fn verbatim(&self, out: &mut Buffer, text: Source<'_>) {
        fenced(out, None, text);
    }

    fn code(&self, out: &mut Buffer, code: &CodeBlock) {
        fenced(out, code.language(), Source::Str(code.source()));
    }

    fn list(&self, out: &mut Buffer, list: &List, level: usize) {
        for (index, item) in list.entries().iter().enumerate() {
            let marker = match list.marker() {
                ListMarker::Bullets => "- ".to_owned(),
                ListMarker::Numbered => format!("{}. ", index + 1),
            };
            let indent = " ".repeat(marker.len());
            out.push_str(&marker);
            let mut lead = Buffer::new("\n");
            write_rich_text(&mut lead, item.text(), None, CellEscaping::Plain);
            let lead_text = lead.into_string();
            let trimmed_lead = lead_text.trim_end_matches(['\n', '\r']);
            let mut first = true;
            for line in trimmed_lead.split('\n') {
                if !first {
                    out.push('\n');
                    out.push_str(&indent);
                }
                first = false;
                out.push_str(line.trim_end_matches('\r'));
            }
            out.push('\n');

            if !item.body().is_empty() {
                let mut child = Buffer::new("\n");
                tabular::blocks(item.body(), level + 1, self, &mut child);
                let rendered = child.into_string();
                if !rendered.is_empty() {
                    let tight = matches!(item.body().blocks().first(), Some(Block::List(_)));
                    if !tight {
                        out.push('\n');
                    }
                    for line in rendered.lines() {
                        if !line.is_empty() {
                            out.push_str(&indent);
                            out.push_str(line);
                        }
                        out.push('\n');
                    }
                }
            }
        }
    }

    fn heading(&self, out: &mut Buffer, level: usize, title: Source<'_>) {
        let Some(title) = inline_heading(title) else {
            return;
        };
        out.repeat('#', level);
        out.push(' ');
        out.push_str(&title);
        out.push('\n');
    }

    fn notice(&self, out: &mut Buffer, notice: &Notice) {
        out.push_str("> **");
        out.push_str(tabular::level_name(notice.level()));
        out.push_str("**");
        if let Some(code) = notice.code_str() {
            out.push_str(" (");
            if let Some(code) = tabular::inline(Source::Str(code)) {
                out.push_all(code);
            }
            out.push(')');
        }
        out.push_str(": ");
        let mut message = Buffer::new("\n");
        write_rich_text(&mut message, notice.message(), None, CellEscaping::Plain);
        let body = message.into_string();
        let trimmed = body.trim_end_matches(['\n', '\r']);
        let mut characters = trimmed.chars().peekable();
        while let Some(character) = characters.next() {
            match character {
                '\r' if characters.peek() == Some(&'\n') => {}
                '\n' | '\r' => {
                    out.push('\n');
                    out.push_str("> ");
                }
                other => out.push(other),
            }
        }
        out.push('\n');
    }

    fn rule(&self, out: &mut Buffer, title: Option<Source<'_>>) {
        if let Some(title) = title.and_then(inline_heading) {
            out.push_str("**");
            out.push_str(&title);
            out.push_str(indoc! {"
                **

                ---
            "});
            return;
        }
        out.push_str("---");
        out.push('\n');
    }

    fn write_table(&self, table: &Table, out: &mut Buffer) -> bool {
        if !ALIGNED {
            return false;
        }
        write_aligned_table(table, out);
        true
    }

    fn write_fields(&self, fields: &Fields, out: &mut Buffer) -> bool {
        if !ALIGNED {
            return false;
        }
        write_aligned_fields(fields, out);
        true
    }
}

#[cfg(feature = "view")]
impl Format for CompactMarkdown {
    fn name(&self) -> FormatName {
        FormatName::MARKDOWN
    }

    fn about(&self) -> &'static str {
        MARKDOWN_ABOUT
    }

    fn write(&self, output: &Output<'_>, sink: &mut Sink<'_>) -> io::Result<()> {
        tabular::write_to(output, &MarkdownDialect::<false>, sink)
    }

    fn stream<'s>(&'s self, sink: Sink<'s>) -> Box<dyn RecordWriter + 's> {
        tabular::stream(&MarkdownDialect::<false>, sink)
    }

    #[cfg(feature = "diagnostics")]
    fn write_error(&self, error: &ErrorBody, sink: &mut Sink<'_>) -> io::Result<()> {
        if let Some((diagnostic, _config)) = error.diagnostic() {
            let text = diagnostic.to_markdown();
            return sink.write_all(text.as_bytes());
        }
        write_default_error(error, sink)
    }
}

#[cfg(feature = "view")]
impl Format for Markdown {
    fn name(&self) -> FormatName {
        FormatName::MARKDOWN
    }

    fn about(&self) -> &'static str {
        MARKDOWN_ABOUT
    }

    fn write(&self, output: &Output<'_>, sink: &mut Sink<'_>) -> io::Result<()> {
        match self.options.table_style {
            MarkdownTableStyle::Compact => {
                tabular::write_to(output, &MarkdownDialect::<false>, sink)
            }
            MarkdownTableStyle::Aligned => {
                tabular::write_to(output, &MarkdownDialect::<true>, sink)
            }
        }
    }

    fn stream<'s>(&'s self, sink: Sink<'s>) -> Box<dyn RecordWriter + 's> {
        match self.options.table_style {
            MarkdownTableStyle::Compact => tabular::stream(&MarkdownDialect::<false>, sink),
            MarkdownTableStyle::Aligned => tabular::stream(&MarkdownDialect::<true>, sink),
        }
    }

    #[cfg(feature = "diagnostics")]
    fn write_error(&self, error: &ErrorBody, sink: &mut Sink<'_>) -> io::Result<()> {
        if let Some((diagnostic, _config)) = error.diagnostic() {
            let text = diagnostic.to_markdown_with(self.options);
            return sink.write_all(text.as_bytes());
        }
        write_default_error(error, sink)
    }
}
