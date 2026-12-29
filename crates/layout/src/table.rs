//! A table of rows and columns.

pub(crate) mod align;
pub(crate) mod column;
pub(crate) mod frame;
pub(crate) mod glyphs;
pub(crate) mod lines;
pub(crate) mod widths;

use std::num::{NonZeroU16, NonZeroUsize};

use ctl_text::{Context, ELLIPSIS, Line, Measurement, Overflow, Renderable, Span, Style, Text};

use self::{
    column::Column,
    frame::{Frame, RowSeparation},
    glyphs::Glyphs,
    lines::{literal, push_cell, rule_line},
    widths::{
        Extent, Framing, WidthBalance, column_floor,
        compact::{self, CompactBounds},
        curve::{CurveSpec, HeaderPresence, build_curves},
        solve,
    },
};

/// Cells between two columns of an unframed table.
const GAP: u16 = 2;

/// The column floor of a table that sets none, in cells.
const DEFAULT_COLUMN_FLOOR: u16 = 8;

/// A table of rows under column headers.
///
/// A table measures its columns, gives each one a width, and renders every
/// cell at its column's width:
///
/// 1. Each column starts at the widest cell it holds.
/// 2. When those widths and the frame fit, the table is exactly that wide.
/// 3. Otherwise shrinkable columns share the available width according to
///    [`width_balance`](Self::width_balance): by default
///    [`WidthBalance::Compact`] chooses column widths that minimize total
///    wrapped table height (then wrapped cell lines and ellipsis truncation),
///    while [`WidthBalance::WidestFirst`] narrows the widest columns first and
///    [`WidthBalance::Proportional`] shares slack by flexible range. No column
///    goes below its column floor, set by [`column_floor`](Self::column_floor).
///    Above that, a keep-words column never goes below its widest segment, and
///    a fold column never goes below its widest cluster. An ellipsis column can
///    shrink to its column floor, or to 1 cell when the floor is 0.
/// 4. When the narrowest widths still do not fit, an unframed table lets its
///    columns run past the width at those limits. A [`Frame::Grid`] table folds
///    its keep-words columns instead, so its frame stays aligned, down to its
///    column floors. It folds only the columns that can fold alone to make it
///    fit, so a short id keeps its word beside a long URL. A table whose limits
///    and frame still do not fit the width draws at those limits and runs past
///    it, framed or not. [`fits`](Self::fits) reports whether a table does not,
///    and a [`Fallback`](crate::Fallback) then draws something else.
/// 5. Each cell renders at its column's width. An ellipsis cell ends in `…`,
///    and a numeric column aligns right.
/// 6. Each column then narrows to its widest rendered line, but never below its
///    column floor. After a column wraps, its widest line fills its width, so
///    no blank strip runs down the whole column. A table sized to its content
///    draws no wider than it needs. An ellipsis column that cut a cell keeps
///    its width, since the cut cell fills it.
///
/// Narrowing never changes the lines: text wrapped at a width wraps the same
/// at its own widest line.
///
/// A column's floor is 0 when the table's floor setting is 0. Otherwise it is
/// the larger of the column's header width and the setting, 8 cells unless
/// [`column_floor`](Self::column_floor) changes it, and never more than the
/// column's natural width. So a header never wraps mid-word, and a short
/// column is never padded.
///
/// A table with no rows and no header draws nothing and measures 0.
#[derive(Clone, Debug)]
pub struct Table {
    columns: Vec<Column>,
    /// The headers of the columns, moved out of them, with each column's
    /// overflow applied. `None` when no column has a header.
    header: Option<Vec<Text>>,
    /// Every row has one cell per column, each with its column's overflow.
    rows: Vec<Vec<Text>>,
    frame: Frame,
    separation: RowSeparation,
    column_floor: u16,
    balance: WidthBalance,
    max_cell_lines: Option<NonZeroU16>,
}

impl Table {
    /// A table with `columns` and no rows, drawn as a [`Frame::Grid`] with no
    /// separation between rows.
    #[must_use]
    pub fn new(columns: impl IntoIterator<Item = Column>) -> Self {
        Self::from_columns(columns.into_iter().collect())
    }

    fn from_columns(mut columns: Vec<Column>) -> Self {
        let titled = columns.iter().any(|column| column.header.is_some());
        let header: Option<Vec<Text>> = titled.then(|| {
            columns
                .iter_mut()
                .map(|column| {
                    column
                        .header
                        .take()
                        .unwrap_or_default()
                        .overflow(column.overflow)
                })
                .collect()
        });
        Self {
            columns,
            header,
            rows: Vec::new(),
            frame: Frame::default(),
            separation: RowSeparation::default(),
            column_floor: DEFAULT_COLUMN_FLOOR,
            balance: WidthBalance::default(),
            max_cell_lines: None,
        }
    }

    /// Sets what the table draws around and between its columns, replacing
    /// the default [`Frame::Grid`].
    #[must_use]
    pub fn frame(mut self, frame: Frame) -> Self {
        self.frame = frame;
        self
    }

    /// Sets what separates consecutive rows, replacing the default
    /// [`RowSeparation::None`].
    #[must_use]
    pub fn row_separation(mut self, separation: RowSeparation) -> Self {
        self.separation = separation;
        self
    }

    /// Sets the narrowest width, in cells, a column gets when it is wider
    /// than that: its floor is the larger of its header width and `cells`,
    /// never more than its natural width. The default is 8. With 0 no column
    /// has a floor, and each goes down to the limit its overflow sets, as in
    /// step 3 of the [`Table`] steps.
    ///
    /// A table whose floors and frame do not fit the width draws at its floors
    /// and runs past the width. Put it in a [`Fallback`](crate::Fallback) to
    /// draw something else then.
    #[must_use]
    pub fn column_floor(mut self, cells: u16) -> Self {
        self.column_floor = cells;
        self
    }

    /// Sets how shrinkable columns share available width when natural widths
    /// exceed the available width, replacing the default
    /// [`WidthBalance::Compact`].
    #[must_use]
    pub const fn width_balance(mut self, balance: WidthBalance) -> Self {
        self.balance = balance;
        self
    }

    /// Limits each body cell to at most `limit` wrapped lines.
    ///
    /// Wrapping without a cap (`None`) is the default so nothing is lost. When
    /// set to `Some(limit)`, a body cell whose wrapped text exceeds `limit`
    /// lines keeps `limit` lines and ends the final kept line with `…`. Header
    /// cells stay whole.
    #[must_use]
    pub const fn max_cell_lines(mut self, limit: Option<NonZeroU16>) -> Self {
        self.max_cell_lines = limit;
        self
    }

    /// Whether the table fits `context`'s width at its narrowest: its
    /// columns at their limits, plus the frame, take no more than the width.
    ///
    /// The limits are the ones the table solves with: a column's floor, or the
    /// limit its overflow sets when that is larger. A grid has the fold limits
    /// of step 4 of the [`Table`] steps and an unframed table the keep-words
    /// limits. A table with nothing to draw fits any width.
    #[must_use]
    pub fn fits(&self, context: &Context) -> bool {
        self.is_blank() || self.within(&self.extents(context), context)
    }

    /// Whether the columns at their limits, with the frame, take no more than
    /// `context`'s width.
    fn within(&self, extents: &[Extent], context: &Context) -> bool {
        self.narrowest(extents) <= u64::from(context.width())
    }

    /// The layout, solved from the table's extents once, when the table fits
    /// `context`'s width, and `None` when it does not. A [`Fallback`]
    /// draws from it, so the table is measured once whichever it draws.
    ///
    /// [`Fallback`]: crate::Fallback
    pub(crate) fn fitting_layout(&self, context: &Context) -> Option<Layout> {
        if self.is_blank() {
            return Some(Layout::default());
        }
        let extents = self.extents(context);
        self.within(&extents, context)
            .then(|| self.layout(extents, context))
    }

    /// The widths that `extents` solve to at `context`'s width.
    fn layout(&self, extents: Vec<Extent>, context: &Context) -> Layout {
        let available = context.width().saturating_sub(self.frame_width());
        let widths = match self.balance {
            WidthBalance::Compact => self.solve_compact(&extents, available, context),
            WidthBalance::WidestFirst | WidthBalance::Proportional => {
                solve(&extents, available, self.frame.framing(), self.balance)
            }
        };
        Layout { extents, widths }
    }

    fn solve_compact(&self, extents: &[Extent], available: u16, context: &Context) -> Vec<u16> {
        match compact::bounds(extents, available, self.frame.framing()) {
            CompactBounds::Resolved(widths) => widths,
            CompactBounds::Optimize { lower, upper } => {
                let all_rows: Vec<&[Text]> = self.grid().collect();
                let overflows: Vec<Overflow> = self
                    .columns
                    .iter()
                    .map(|column| self.cell_overflow(column))
                    .collect();
                let header = if self.header.is_some() {
                    HeaderPresence::Present
                } else {
                    HeaderPresence::Absent
                };
                let spec = CurveSpec {
                    all_rows: &all_rows,
                    overflows: &overflows,
                    header,
                    max_cell_lines: self.max_cell_lines,
                    context,
                };
                let problem = build_curves(&spec, &lower, &upper, available);
                compact::optimize(
                    &lower,
                    available,
                    &problem.base_row_heights,
                    &problem.curves,
                )
            }
        }
    }

    /// The table drawn from `layout`.
    pub(crate) fn draw(&self, layout: &Layout, context: &Context) -> Vec<Line> {
        if self.is_blank() {
            return Vec::new();
        }
        let cells = self.render_cells(&layout.widths, context);
        let widths = narrowed(&cells, &layout.widths, &layout.extents);
        let glyphs = Glyphs::for_chars(context.box_chars());
        self.compose(&cells, &widths, &glyphs)
    }

    /// Adds a row of `&str`, `String`, [`Text`], or anything else that
    /// converts to a [`Text`].
    ///
    /// The column's overflow replaces the cell's own. A row with fewer cells
    /// than the table has columns gets empty cells, and cells past the last
    /// column are dropped.
    #[must_use]
    pub fn row<C: Into<Text>>(self, cells: impl IntoIterator<Item = C>) -> Self {
        self.push_row(cells.into_iter().map(Into::into).collect())
    }

    /// Adds every row of `rows` in order, as [`row`](Self::row) adds one.
    #[must_use]
    pub fn rows<C, R>(self, rows: impl IntoIterator<Item = R>) -> Self
    where
        R: IntoIterator<Item = C>,
        C: Into<Text>,
    {
        rows.into_iter().fold(self, Self::row)
    }

    fn push_row(mut self, mut cells: Vec<Text>) -> Self {
        cells.resize_with(self.columns.len(), Text::new);
        let cells = cells
            .into_iter()
            .zip(&self.columns)
            .map(|(cell, column)| cell.overflow(column.overflow))
            .collect();
        self.rows.push(cells);
        self
    }

    /// The rows, so a [`Record`](crate::Record) can change its frame without
    /// losing them.
    pub(crate) fn into_rows(self) -> Vec<Vec<Text>> {
        self.rows
    }

    /// Whether there is nothing to draw: no columns, or neither a header nor
    /// a row. A grid would otherwise draw an empty box.
    fn is_blank(&self) -> bool {
        self.columns.is_empty() || (self.header.is_none() && self.rows.is_empty())
    }

    /// Cells taken by the frame and the gaps, for the columns it has.
    fn frame_width(&self) -> u16 {
        let count = u16::try_from(self.columns.len()).unwrap_or(u16::MAX);
        match self.frame.framing() {
            Framing::Framed => count.saturating_mul(3).saturating_add(1),
            Framing::Unframed => count.saturating_sub(1).saturating_mul(GAP),
        }
    }

    /// The header row, when there is one, then every row.
    fn grid(&self) -> impl Iterator<Item = &[Text]> {
        self.header.iter().chain(&self.rows).map(Vec::as_slice)
    }

    /// The overflow a cell of `column` renders with. A grid folds, so a
    /// keep-words column folds a word wider than itself and the frame stays
    /// aligned.
    fn cell_overflow(&self, column: &Column) -> Overflow {
        match self.frame.framing() {
            Framing::Framed if column.overflow == Overflow::KeepWords => Overflow::Fold,
            Framing::Framed | Framing::Unframed => column.overflow,
        }
    }

    fn extents(&self, context: &Context) -> Vec<Extent> {
        let framing = self.frame.framing();
        self.columns
            .iter()
            .enumerate()
            .map(|(index, column)| {
                let mut extent = Extent {
                    natural: 0,
                    minimum: 0,
                    floor: 0,
                    column_floor: 0,
                    share: column.share,
                };
                let mut header = 0;
                let cells = self
                    .grid()
                    .enumerate()
                    .filter_map(|(row, cells)| Some((row, cells.get(index)?)));
                for (row, cell) in cells {
                    let measured = cell.measure(context);
                    if row == 0 && self.header.is_some() {
                        header = measured.maximum();
                    }
                    let floor = match framing {
                        Framing::Framed if column.overflow != Overflow::Fold => cell
                            .measure_as(context, Overflow::Fold)
                            .minimum()
                            .min(measured.minimum()),
                        Framing::Framed | Framing::Unframed => measured.minimum(),
                    };
                    extent.natural = extent.natural.max(measured.maximum());
                    extent.minimum = extent.minimum.max(measured.minimum());
                    extent.floor = extent.floor.max(floor);
                }
                extent.column_floor = column_floor(extent.natural, header, self.column_floor);
                extent
            })
            .collect()
    }

    /// The width of the table with every column at its limit and the frame
    /// around them, as [`Extent::limit`] gives each limit.
    fn narrowest(&self, extents: &[Extent]) -> u64 {
        let framing = self.frame.framing();
        extents
            .iter()
            .fold(u64::from(self.frame_width()), |total, extent| {
                total.saturating_add(u64::from(extent.limit(framing)))
            })
    }

    /// Rows of cells rendered at `widths`.
    fn render_cells(&self, widths: &[u16], context: &Context) -> Vec<Vec<Vec<Line>>> {
        let has_header = self.header.is_some();
        self.grid()
            .enumerate()
            .map(|(row_index, row)| {
                let is_header = has_header && row_index == 0;
                row.iter()
                    .zip(widths)
                    .zip(&self.columns)
                    .map(|((cell, width), column)| {
                        let context = context.at_width(*width);
                        let lines = cell.render_as(&context, self.cell_overflow(column));
                        if !is_header && let Some(limit) = self.max_cell_lines {
                            cap_cell_lines(lines, limit, *width)
                        } else {
                            lines
                        }
                    })
                    .collect()
            })
            .collect()
    }

    fn row_lines(&self, cells: &[Vec<Line>], widths: &[u16], glyphs: &Glyphs) -> Vec<Line> {
        let height = cells.iter().map(Vec::len).max().unwrap_or(0).max(1);
        let empty = Line::new();
        let framing = self.frame.framing();
        let (edge, gap, padding) = match framing {
            Framing::Framed => (
                glyphs.outer.to_string(),
                glyphs.inner.to_string(),
                " ".to_owned(),
            ),
            Framing::Unframed => (String::new(), " ".repeat(usize::from(GAP)), String::new()),
        };
        (0..height)
            .map(|index| {
                let mut line = Line::from(literal(&edge));
                for (column, (width, spec)) in widths.iter().zip(&self.columns).enumerate() {
                    if column > 0 {
                        line.push(literal(&gap));
                    }
                    line.push(literal(&padding));
                    let cell = cells
                        .get(column)
                        .and_then(|lines| lines.get(index))
                        .unwrap_or(&empty);
                    push_cell(&mut line, cell, *width, spec.align);
                    line.push(literal(&padding));
                }
                match framing {
                    Framing::Framed => line.push(literal(&edge)),
                    Framing::Unframed => line.trim_end(),
                }
                line
            })
            .collect()
    }

    fn compose(&self, cells: &[Vec<Vec<Line>>], widths: &[u16], glyphs: &Glyphs) -> Vec<Line> {
        let header = self.header.is_some();
        let framing = self.frame.framing();
        let total = widths
            .iter()
            .fold(self.frame_width(), |sum, width| sum.saturating_add(*width));
        let blank_cells = vec![Vec::new(); widths.len()];
        let mut lines = Vec::new();
        match framing {
            Framing::Framed => lines.push(glyphs.top.line(widths)),
            Framing::Unframed => {}
        }
        for (index, row) in cells.iter().enumerate() {
            if header && index == 1 {
                match self.frame {
                    Frame::Grid => lines.push(glyphs.header.line(widths)),
                    Frame::HeaderRule => lines.push(rule_line(glyphs.rule, total)),
                    Frame::Plain => {}
                }
            } else if index > 0 {
                match (self.separation, framing) {
                    (RowSeparation::Rule, Framing::Framed) => lines.push(glyphs.row.line(widths)),
                    (RowSeparation::Rule, Framing::Unframed) => {
                        lines.push(rule_line(glyphs.rule, total));
                    }
                    (RowSeparation::Blank, Framing::Framed | Framing::Unframed) => {
                        lines.extend(self.row_lines(&blank_cells, widths, glyphs));
                    }
                    (RowSeparation::None, Framing::Framed | Framing::Unframed) => {}
                }
            }
            lines.extend(self.row_lines(row, widths, glyphs));
        }
        match framing {
            Framing::Framed => lines.push(glyphs.bottom.line(widths)),
            Framing::Unframed => {}
        }
        lines
    }
}

/// The extents of a table's columns and the widths solved from them at one
/// width.
#[derive(Debug, Default)]
pub(crate) struct Layout {
    extents: Vec<Extent>,
    widths: Vec<u16>,
}

/// Each of `widths` lowered to the widest line its column rendered, step 6 of
/// [`Table`], but not below its column floor, which `extents` hold. A width
/// never grows: a word kept whole past its column's width runs past it as
/// before.
fn narrowed(cells: &[Vec<Vec<Line>>], widths: &[u16], extents: &[Extent]) -> Vec<u16> {
    widths
        .iter()
        .zip(extents)
        .enumerate()
        .map(|(index, (width, extent))| {
            cells
                .iter()
                .filter_map(|row| row.get(index))
                .flatten()
                .map(Line::width)
                .max()
                .unwrap_or(0)
                .max(extent.column_floor)
                .min(*width)
        })
        .collect()
}

fn cap_cell_lines(mut lines: Vec<Line>, limit: NonZeroU16, width: u16) -> Vec<Line> {
    let keep = NonZeroUsize::from(limit).get();
    if lines.len() <= keep {
        return lines;
    }
    lines.truncate(keep);
    if let Some(last) = lines.last_mut() {
        *last = mark_line_truncated(last, width);
    }
    lines
}

fn mark_line_truncated(line: &Line, width: u16) -> Line {
    if width == 0 {
        return Line::new();
    }
    let (style, href) = line.spans().last().map_or((Style::new(), None), |span| {
        (span.style(), span.link().cloned())
    });
    let fits_ellipsis = line.width() < width;
    let suffix = if fits_ellipsis { ELLIPSIS } else { " " };
    let span = href.map_or_else(
        || Span::new(suffix, style),
        |target| Span::linked(suffix, style, target),
    );
    let mut marked = line.clone();
    marked.push(span);
    if fits_ellipsis { marked } else { marked.truncate(width) }
}

impl Renderable for Table {
    fn measure(&self, context: &Context) -> Measurement {
        if self.is_blank() {
            return Measurement::exact(0);
        }
        let extents = self.extents(context);
        let frame = u64::from(self.frame_width());
        let natural = extents.iter().fold(frame, |total, extent| {
            total.saturating_add(u64::from(extent.natural))
        });
        let narrowest = self.narrowest(&extents);
        Measurement::new(
            u16::try_from(narrowest).unwrap_or(u16::MAX),
            u16::try_from(natural).unwrap_or(u16::MAX),
        )
    }

    fn render(&self, context: &Context) -> Vec<Line> {
        if self.is_blank() {
            return Vec::new();
        }
        let layout = self.layout(self.extents(context), context);
        self.draw(&layout, context)
    }
}
