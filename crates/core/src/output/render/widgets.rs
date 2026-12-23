//! Document-to-widget renderer and leaf renderable widgets.

use std::cell::OnceCell;
use std::num::NonZeroU16;

use ctl_layout::{
    Breakpoint, Column, Definitions, Fallback, Indent, Record, Rule as RuleWidget, Stack,
    Table as TableWidget, WidthBalance,
};
use ctl_term::{ColorDepth, Encoder, Hyperlinks};
use ctl_text::unsafe_chars::{Keep, strip_unsafe};
use ctl_text::{
    Context, Line, Measurement, Overflow, Renderable, Span as StyledSpan, Style, Text as StyledText,
};

use super::RenderOptions;
#[cfg(feature = "highlight")]
use super::highlight;
use crate::color::ColorMode;
use crate::document::{
    Block, CellLineLimit, CodeBlock, Document, Fields, List, ListMarker, Notice, NoticeLevel, Role,
    Section, Table, TableFit, Text,
};

/// Natural width of a horizontal rule in an unbounded context.
const NATURAL_RULE_WIDTH: u16 = 40;

/// Semantic document renderer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Renderer {
    options: RenderOptions,
    /// The column floor, resolved once for every table of the document.
    column_floor: u16,
    /// The table fit, resolved once for every table of the document.
    table_fit: TableFit,
    /// The width balance, resolved once for every table of the document.
    table_balance: WidthBalance,
    /// Default relative column shares, resolved once for every table.
    column_shares: Vec<NonZeroU16>,
    /// Default wrapped body cell line limit, resolved once for every table.
    max_cell_lines: Option<NonZeroU16>,
    /// Resolved `nishiki` syntax theme name, if highlighting is enabled.
    #[cfg(feature = "highlight")]
    syntax_theme: Option<String>,
}

impl Renderer {
    /// Build a renderer. It reads the environment for table and syntax settings
    /// here, once, and not for each block.
    pub(super) fn new(options: &RenderOptions) -> Self {
        Self {
            options: *options,
            column_floor: options.resolved_column_floor(),
            table_fit: options.resolved_table_fit(),
            table_balance: options.resolved_table_balance(),
            column_shares: options.resolved_column_shares(),
            max_cell_lines: options.resolved_max_cell_lines(),
            #[cfg(feature = "highlight")]
            syntax_theme: options.resolved_syntax_theme(),
        }
    }

    /// Render one document to a newline-terminated string, as
    /// [`Document::render`] says.
    pub(super) fn render(&self, document: &Document) -> String {
        let context = self
            .options
            .width
            .or(self.options.fallback_width)
            .map_or_else(Context::unbounded, Context::new);
        let lines = self.widget(document).render(&context);
        let always = self.options.color == ColorMode::Always;
        let depth = always.then_some(ColorDepth::TrueColor);
        Encoder::new(depth)
            .hyperlinks(Hyperlinks::from(always))
            .encode(&lines)
    }

    /// The document as one widget, with every role resolved through the
    /// theme. The caller picks the width and writes the lines.
    pub(super) fn widget(&self, document: &Document) -> Stack<'static> {
        document
            .blocks()
            .iter()
            .fold(Stack::new().spacing(1), |stack, block| {
                stack.push(self.block(block))
            })
    }

    fn block(&self, block: &Block) -> Box<dyn Renderable> {
        match block {
            Block::Heading(text) => Box::new(self.text(text, Some(Role::Heading))),
            Block::Paragraph(text) => Box::new(self.text(text, None)),
            Block::Verbatim(value) => Box::new(Verbatim::new(value)),
            Block::Code(code) => Box::new(self.code_block(code)),
            Block::List(list) => Box::new(self.list(list)),
            Block::Fields(fields) => Box::new(self.fields(fields)),
            Block::Table(table) => self.table(table),
            Block::Section(section) => Box::new(self.section(section)),
            Block::Notice(notice) => Box::new(self.notice(notice)),
            Block::Rule(rule) => Box::new(Divider(
                rule.title().map_or_else(RuleWidget::new, |title| {
                    RuleWidget::titled(self.text(title, Some(Role::Heading)))
                }),
            )),
        }
    }

    /// The heading directly over the body. There is no blank line between them
    /// and no indent, so a section's tables line up with the document's.
    fn section(&self, section: &Section) -> Stack<'static> {
        Stack::new()
            .push(self.text(section.title(), Some(Role::Heading)))
            .push(self.widget(section.body()))
    }

    fn code_block(&self, code: &CodeBlock) -> Preformatted {
        #[cfg(feature = "highlight")]
        if self.options.color != ColorMode::Never
            && let Some(language) = code.language()
            && let Some(theme_name) = self.syntax_theme.as_deref()
            && let Some(lines) = highlight::highlight_lines(language, code.source(), theme_name)
        {
            return Preformatted { lines };
        }
        Preformatted::plain(code.source())
    }

    fn list(&self, list: &List) -> Stack<'static> {
        let count = list.entries().len();
        let marker_width: u16 = match list.marker() {
            ListMarker::Bullets => 2,
            ListMarker::Numbered => {
                let digits = count.max(1).to_string().len();
                u16::try_from(digits.saturating_add(2)).unwrap_or(u16::MAX)
            }
        };
        let marker_style = self.options.theme.role_style(Role::Muted);
        let mut stack = Stack::new();
        for (index, item) in list.entries().iter().enumerate() {
            let marker = match list.marker() {
                ListMarker::Bullets => "· ".to_owned(),
                ListMarker::Numbered => {
                    let num_width = usize::from(marker_width).saturating_sub(2);
                    format!("{:>num_width$}. ", index.saturating_add(1))
                }
            };
            let lead = HangingEntry {
                marker,
                marker_width,
                marker_style,
                text: self.text(item.text(), None),
            };
            if item.body().is_empty() {
                stack = stack.push(lead);
            } else {
                let tight = matches!(item.body().blocks().first(), Some(Block::List(_)));
                let item_stack = Stack::new()
                    .spacing(u16::from(!tight))
                    .push(lead)
                    .push(Indent::new(marker_width, self.widget(item.body())));
                stack = stack.push(item_stack);
            }
        }
        stack
    }

    fn fields(&self, fields: &Fields) -> Record {
        fields.rows().iter().fold(
            Record::new().style(self.options.resolved_record_style()),
            |record, (label, value)| {
                record.row(self.text(label, Some(Role::Code)), self.text(value, None))
            },
        )
    }

    fn table(&self, table: &Table) -> Box<dyn Renderable> {
        let count = table
            .rows()
            .iter()
            .map(Vec::len)
            .chain([table.headers().len(), table.columns().len()])
            .max()
            .unwrap_or_default();
        let policy = table.stacked();
        let floor = if policy.is_some() { 0 } else { self.column_floor };
        let grid = TableWidget::new((0..count).map(|index| self.column(table, index)))
            .frame(self.options.resolved_frame())
            .row_separation(self.options.resolved_row_separation())
            .column_floor(floor)
            .width_balance(self.table_balance)
            .max_cell_lines(
                table
                    .cell_line_limit()
                    .map_or(self.max_cell_lines, CellLineLimit::into_option),
            )
            .rows(table.rows().iter().map(|row| {
                row.iter()
                    .enumerate()
                    .map(|(index, cell)| self.text(cell, table.cell_role_for(index)))
                    .collect::<Vec<_>>()
            }));
        if let Some(policy) = policy {
            let definitions = self.definitions(table, policy.label_columns());
            return Box::new(Breakpoint::new(policy.width(), definitions, grid));
        }
        match table.fit().unwrap_or(self.table_fit) {
            TableFit::Stack if !table.rows().is_empty() => {
                let stacked = StackedForm {
                    renderer: self.clone(),
                    table: table.clone(),
                    count,
                    built: OnceCell::new(),
                };
                Box::new(Fallback::new(stacked, grid))
            }
            TableFit::Stack | TableFit::Wrap => Box::new(grid),
        }
    }

    /// Each row as entries: its first `label_columns` cells as labels in the
    /// code role, and the rest as the description under them.
    fn definitions(&self, table: &Table, label_columns: usize) -> Definitions {
        table
            .rows()
            .iter()
            .fold(Definitions::new(), |definitions, row| {
                let (labels, description) = row.split_at(row.len().min(label_columns));
                definitions.entry(
                    labels.iter().map(|cell| self.text(cell, Some(Role::Code))),
                    description.iter().map(|cell| self.text(cell, None)),
                )
            })
    }

    /// The form of a table of `count` columns that does not fit.
    ///
    /// With headers, each row is its first cell as a title in the heading
    /// role, over a record of one header and value line for each other
    /// column, in the resolved record style, with a blank line between rows.
    /// Without headers there are no names to show, so each row is its first
    /// cell as a label over the others.
    fn stacked(&self, table: &Table, count: usize) -> Box<dyn Renderable> {
        if table.headers().is_empty() {
            return Box::new(self.definitions(table, 1));
        }
        let style = self.options.resolved_record_style();
        let cell = |row: &[Text], index: usize, default: Option<Role>| {
            row.get(index)
                .map_or_else(StyledText::new, |cell| self.text(cell, default))
        };
        Box::new(
            table
                .rows()
                .iter()
                .fold(Stack::new().spacing(1), |stack, row| {
                    let record = (1..count).fold(Record::new().style(style), |record, index| {
                        record.row(
                            cell(table.headers(), index, Some(Role::Heading)),
                            cell(row, index, table.cell_role_for(index)),
                        )
                    });
                    stack.push(
                        Stack::new()
                            .push(cell(row, 0, Some(Role::Heading)))
                            .push(record),
                    )
                }),
        )
    }

    fn column(&self, table: &Table, index: usize) -> Column {
        let column = if table.headers().is_empty() {
            Column::untitled()
        } else {
            Column::new(
                table
                    .headers()
                    .get(index)
                    .map_or_else(StyledText::new, |header| {
                        self.text(header, Some(Role::Heading))
                    }),
            )
        };
        let column = if table.is_ellipsis_column(index) {
            column.overflow(Overflow::Ellipsis)
        } else {
            column
        };
        let column = if table.is_numeric_column(index) { column.numeric() } else { column };
        match table
            .column_share_for(index)
            .or_else(|| self.column_shares.get(index).copied())
        {
            Some(share) => column.share(share),
            None => column,
        }
    }

    fn notice(&self, notice: &Notice) -> StyledText {
        let theme = self.options.theme;
        let label = match notice.level() {
            NoticeLevel::Success => "success",
            NoticeLevel::Warning => "warning",
            NoticeLevel::Error => "error",
        };
        let separator = theme.role_style(Role::Plain);
        let mut text = StyledText::styled(label, theme.label_style(notice.level()));
        if let Some(code) = notice.code_str() {
            text.push(" · ", separator);
            text.push(code, theme.role_style(Role::Muted));
        }
        text.push(" · ", separator);
        self.push_spans(&mut text, notice.message(), None);
        text
    }

    /// `text` with each span in its role's style. A plain span takes
    /// `default` when one is given, so a heading or a typed column styles
    /// the text a CLI left plain.
    fn text(&self, text: &Text, default: Option<Role>) -> StyledText {
        let mut styled = StyledText::new();
        self.push_spans(&mut styled, text, default);
        styled
    }

    fn push_spans(&self, target: &mut StyledText, text: &Text, default: Option<Role>) {
        let theme = self.options.theme;
        for span in text.spans() {
            if span.role() == Role::LineBreak {
                target.push("\n", theme.role_style(Role::Plain));
                continue;
            }
            let role = match (span.role(), default) {
                (Role::Plain, Some(default)) => default,
                (role, _) => role,
            };
            let style = theme.role_style(role);
            match span.link() {
                Some(link) => target.push_linked(span.text(), style, link.clone()),
                None => target.push(span.text(), style),
            }
        }
    }
}

/// The stacked form of a table, built the first time it is measured or drawn
/// and kept, so a table that fits never builds it and one that does not builds
/// it once.
struct StackedForm {
    renderer: Renderer,
    table: Table,
    count: usize,
    built: OnceCell<Box<dyn Renderable>>,
}

impl StackedForm {
    fn form(&self) -> &dyn Renderable {
        self.built
            .get_or_init(|| self.renderer.stacked(&self.table, self.count))
            .as_ref()
    }
}

impl Renderable for StackedForm {
    fn measure(&self, context: &Context) -> Measurement {
        self.form().measure(context)
    }

    fn render(&self, context: &Context) -> Vec<Line> {
        self.form().render(context)
    }
}

/// One list entry drawn with its marker in front of the first line and wrapped
/// continuation lines aligned under the first column of the entry's text.
struct HangingEntry {
    marker: String,
    marker_width: u16,
    marker_style: Style,
    text: StyledText,
}

impl HangingEntry {
    fn inner(&self, context: &Context) -> Context {
        context.at_width(context.width().saturating_sub(self.marker_width).max(1))
    }
}

impl Renderable for HangingEntry {
    fn measure(&self, context: &Context) -> Measurement {
        let inner = self.text.measure(&self.inner(context));
        Measurement::new(
            inner.minimum().saturating_add(self.marker_width),
            inner.maximum().saturating_add(self.marker_width),
        )
    }

    fn render(&self, context: &Context) -> Vec<Line> {
        let rendered = self.text.render(&self.inner(context));
        if rendered.is_empty() {
            return vec![Line::from(StyledSpan::new(&self.marker, self.marker_style))];
        }
        let pad = " ".repeat(usize::from(self.marker_width));
        rendered
            .into_iter()
            .enumerate()
            .map(|(index, line)| {
                let mut prefixed = Line::new();
                if index == 0 {
                    prefixed.push(StyledSpan::new(&self.marker, self.marker_style));
                } else {
                    prefixed.push(StyledSpan::new(&pad, Style::new()));
                }
                for span in line.spans() {
                    prefixed.push(span.clone());
                }
                prefixed
            })
            .collect()
    }
}

/// Preformatted or syntax-highlighted lines drawn verbatim at any width.
#[derive(Debug)]
struct Preformatted {
    lines: Vec<Line>,
}

impl Preformatted {
    fn plain(value: &str) -> Self {
        let kept = strip_unsafe(value, Keep::NewlineAndTab);
        let kept = kept.trim_end_matches('\n');
        let lines = if kept.is_empty() {
            Vec::new()
        } else {
            kept.split('\n')
                .map(|line| Line::from(StyledSpan::new(line, Style::new())))
                .collect()
        };
        Self { lines }
    }
}

impl Renderable for Preformatted {
    fn measure(&self, _: &Context) -> Measurement {
        Measurement::exact(self.lines.iter().map(Line::width).max().unwrap_or(0))
    }

    fn render(&self, _: &Context) -> Vec<Line> {
        self.lines.clone()
    }
}

/// Preformatted lines, drawn as given at any width.
#[derive(Debug)]
struct Verbatim {
    inner: Preformatted,
}

impl Verbatim {
    fn new(value: &str) -> Self {
        Self {
            inner: Preformatted::plain(value),
        }
    }
}

impl Renderable for Verbatim {
    fn measure(&self, context: &Context) -> Measurement {
        self.inner.measure(context)
    }

    fn render(&self, context: &Context) -> Vec<Line> {
        self.inner.render(context)
    }
}

/// A rule that measures to [`NATURAL_RULE_WIDTH`] when unbounded and fills
/// whatever width it is given otherwise.
struct Divider(RuleWidget);

impl Renderable for Divider {
    fn measure(&self, context: &Context) -> Measurement {
        let measured = self.0.measure(context);
        Measurement::new(
            measured.minimum(),
            measured.maximum().max(NATURAL_RULE_WIDTH),
        )
    }

    fn render(&self, context: &Context) -> Vec<Line> {
        let target = if context.is_unbounded() {
            self.measure(context).maximum().min(context.width())
        } else {
            context.width()
        };
        self.0.render(&context.at_width(target))
    }
}
