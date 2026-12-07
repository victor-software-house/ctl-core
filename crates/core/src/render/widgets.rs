//! Document-to-widget renderer and leaf renderable widgets.

use std::cell::OnceCell;
use std::num::NonZeroU16;

use ctl_layout::{
    Breakpoint, Column, Definitions, Fallback, Record, Rule as RuleWidget, Stack,
    Table as TableWidget, WidthBalance,
};
use ctl_term::{ColorDepth, Encoder, Hyperlinks};
use ctl_text::unsafe_chars::{Keep, strip_unsafe};
use ctl_text::{
    Context, Line, Measurement, Overflow, Renderable, Span as StyledSpan, Style, Text as StyledText,
};

use super::RenderOptions;
use crate::color::ColorMode;
use crate::document::{
    Block, CellLineLimit, Document, Fields, Notice, NoticeLevel, Role, Section, Table, TableFit,
    Text,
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
}

impl Renderer {
    /// Build a renderer. It reads the environment for table layout settings
    /// here, once, and not for each table.
    pub(super) fn new(options: &RenderOptions) -> Self {
        Self {
            options: *options,
            column_floor: options.resolved_column_floor(),
            table_fit: options.resolved_table_fit(),
            table_balance: options.resolved_table_balance(),
            column_shares: options.resolved_column_shares(),
            max_cell_lines: options.resolved_max_cell_lines(),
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

    fn fields(&self, fields: &Fields) -> Record {
        fields.rows().iter().fold(
            Record::new().style(self.options.resolved_record_style()),
            |record, (label, value)| record.row(self.text(label, None), self.text(value, None)),
        )
    }

    fn table(&self, table: &Table) -> Box<dyn Renderable> {
        let count = table
            .rows()
            .iter()
            .map(Vec::len)
            .fold(table.headers().len(), usize::max);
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
                    .map(|(index, cell)| self.text(cell, cell_role(table, index)))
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
    /// token role, and the rest as the description under them.
    fn definitions(&self, table: &Table, label_columns: usize) -> Definitions {
        table
            .rows()
            .iter()
            .fold(Definitions::new(), |definitions, row| {
                let (labels, description) = row.split_at(row.len().min(label_columns));
                definitions.entry(
                    labels.iter().map(|cell| self.text(cell, Some(Role::Token))),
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
                            cell(row, index, cell_role(table, index)),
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
        let column = if table.ellipsis_columns().contains(&index) {
            column.overflow(Overflow::Ellipsis)
        } else {
            column
        };
        let column =
            if table.numeric_columns().contains(&index) { column.numeric() } else { column };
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
        if let Some(code) = notice.code_value() {
            text.push(" · ", separator);
            text.push(code, theme.role_style(Role::Muted));
        }
        text.push(" · ", separator);
        self.push_spans(&mut text, notice.message(), None);
        text
    }

    /// `text` with each span in its role's style. A plain span takes
    /// `default` when one is given, so a heading or a token column styles
    /// the text a CLI left plain.
    fn text(&self, text: &Text, default: Option<Role>) -> StyledText {
        let mut styled = StyledText::new();
        self.push_spans(&mut styled, text, default);
        styled
    }

    fn push_spans(&self, target: &mut StyledText, text: &Text, default: Option<Role>) {
        let theme = self.options.theme;
        for span in text.spans() {
            let role = match (span.role(), default) {
                (Role::Plain, Some(default)) => default,
                (role, _) => role,
            };
            let style = theme.role_style(role);
            match span.link() {
                Some(link) => target.push_linked(span.value(), style, link.clone()),
                None => target.push(span.value(), style),
            }
        }
    }
}

/// The stacked form of a table, built the first time it is measured or drawn
/// and kept, so a table that fits never builds it and one that does not builds
/// it once.
///
/// It owns a copy of the table because the widget tree outlives the document
/// it was built from; the copy costs what building the grid beside it costs.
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

/// The role a table cell's plain spans take: a token column's, then an id
/// column's, then none.
fn cell_role(table: &Table, index: usize) -> Option<Role> {
    if table.token_column_index() == Some(index) {
        Some(Role::Token)
    } else if table.id_column_index() == Some(index) {
        Some(Role::Id)
    } else {
        None
    }
}

/// Preformatted lines, drawn as given at any width.
///
/// The unsafe characters go, newline and tab aside, and so do the newlines at
/// the end. A tab expands to the next multiple of 8 cells from the start of
/// its line, since a span holds no tab. Trailing spaces stay.
#[derive(Debug)]
struct Verbatim {
    lines: Vec<Line>,
}

impl Verbatim {
    fn new(value: &str) -> Self {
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

impl Renderable for Verbatim {
    fn measure(&self, _: &Context) -> Measurement {
        Measurement::exact(self.lines.iter().map(Line::width).max().unwrap_or(0))
    }

    fn render(&self, _: &Context) -> Vec<Line> {
        self.lines.clone()
    }
}

/// A rule across the width, or across [`NATURAL_RULE_WIDTH`] cells in an
/// unbounded context, which [`Context::is_unbounded`] reports. A rule has no
/// natural width, so it would otherwise fill the largest width.
#[derive(Debug)]
struct Divider(RuleWidget);

impl Divider {
    fn context(context: &Context) -> Context {
        if context.is_unbounded() {
            context.at_width(NATURAL_RULE_WIDTH)
        } else {
            context.clone()
        }
    }
}

impl Renderable for Divider {
    fn measure(&self, context: &Context) -> Measurement {
        self.0.measure(&Self::context(context))
    }

    fn render(&self, context: &Context) -> Vec<Line> {
        self.0.render(&Self::context(context))
    }
}
