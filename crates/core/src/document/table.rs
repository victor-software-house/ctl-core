//! Semantic table block and its per-table layout overrides.

use std::num::NonZeroU16;

#[cfg(doc)]
use super::Role;
use super::Text;

/// Rows of cells under an optional header row.
///
/// The table has as many columns as its longest row or its header row. A
/// shorter row gets empty cells. Column marks, such as [`Self::id_column`],
/// choose the role of a column's plain cells and how it is cut or aligned.
///
/// A table with no [`Self::stacked_below`] threshold renders with column
/// floors, and stacks its rows as records when it cannot fit, as
/// `RenderOptions::table_fit` and [`Self::stacking`] decide.
///
/// Every cell wraps inside its column by default, so a long title stays
/// whole.
///
/// ```
/// use ctl_core::document::Table;
///
/// let table = Table::new(["id", "title", "age"])
///     .id_column(0)
///     .numeric_column(2)
///     .row(["A-1", "Ship the release", "3"]);
/// assert_eq!(table.rows().len(), 1);
/// assert_eq!(table.id_column_index(), Some(0));
/// ```
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Table {
    headers: Vec<Text>,
    rows: Vec<Vec<Text>>,
    token_column: Option<usize>,
    id_column: Option<usize>,
    ellipsis_columns: Vec<usize>,
    numeric_columns: Vec<usize>,
    column_shares: Vec<(usize, NonZeroU16)>,
    stacked_below: Option<Stacked>,
    stacking: Option<TableFit>,
    max_cell_lines: Option<CellLineLimit>,
}

impl Table {
    /// Start a table with no header row.
    #[must_use]
    pub fn plain() -> Self {
        Self::default()
    }

    /// Start a table with one header cell per item of `headers`.
    #[must_use]
    pub fn new(headers: impl IntoIterator<Item = impl Into<Text>>) -> Self {
        Self {
            headers: headers.into_iter().map(Into::into).collect(),
            ..Self::default()
        }
    }

    /// Draw the plain cells of column `index` (counted from 0) as
    /// [`Role::Token`].
    #[must_use]
    pub const fn token_column(mut self, index: usize) -> Self {
        self.token_column = Some(index);
        self
    }

    /// Draw the plain cells of column `index` (counted from 0) as
    /// [`Role::Id`].
    #[must_use]
    pub const fn id_column(mut self, index: usize) -> Self {
        self.id_column = Some(index);
        self
    }

    /// Mark column `index` (counted from 0) as text that may be cut short.
    ///
    /// A cell too wide for its column keeps one line and ends in `…`, so
    /// the reader loses the rest of it. The column gives up its width before
    /// a column of whole words does. Leave columns unmarked, a title or a
    /// summary included: every cell wraps by default and nothing is lost.
    /// Never mark a value a reader copies out, such as a URL or a path. Call
    /// it once per column.
    #[must_use]
    pub fn ellipsis_column(mut self, index: usize) -> Self {
        self.ellipsis_columns.push(index);
        self
    }

    /// Mark column `index` (counted from 0) as numbers.
    ///
    /// Every cell of the column, header included, aligns right, so numbers
    /// line up on their last digit. Call it once per column.
    #[must_use]
    pub fn numeric_column(mut self, index: usize) -> Self {
        self.numeric_columns.push(index);
        self
    }

    /// Set the relative width share of column `index` (counted from 0) when
    /// the table narrows to fit a width, in place of render options and
    /// `CTL_CORE_COLUMN_SHARES`.
    ///
    /// Calling this again for the same column replaces its earlier share.
    #[must_use]
    pub fn column_share(mut self, index: usize, share: NonZeroU16) -> Self {
        if let Some((_, existing)) = self
            .column_shares
            .iter_mut()
            .find(|(column, _)| *column == index)
        {
            *existing = share;
        } else {
            self.column_shares.push((index, share));
        }
        self
    }

    /// Limit each body cell of this table to at most `limit` wrapped lines, in
    /// place of render options and `CTL_CORE_MAX_CELL_LINES`.
    ///
    /// `Some(n)` keeps at most `n` wrapped lines per body cell and ends the
    /// last kept line with `…` when lines were cut. `None` disables any cap
    /// set on the render options or environment for this table so every cell
    /// wraps whole.
    #[must_use]
    pub const fn max_cell_lines(mut self, limit: Option<NonZeroU16>) -> Self {
        self.max_cell_lines = Some(CellLineLimit::from_option(limit));
        self
    }

    /// Stack each row when the available width is below `width` cells.
    ///
    /// The first `label_columns` cells of a row form its label line. The
    /// remaining cells form the indented description under it. The label cells
    /// are drawn as [`Role::Token`].
    #[must_use]
    pub const fn stacked_below(mut self, width: u16, label_columns: usize) -> Self {
        self.stacked_below = Some(Stacked {
            width,
            label_columns,
        });
        self
    }

    /// Set what this table does when its columns do not fit the width, in
    /// place of the render options and `CTL_CORE_TABLE_FIT`.
    ///
    /// [`TableFit::Stack`] draws each row as a record, and [`TableFit::Wrap`]
    /// keeps the grid at its column floors and lets it run past the width.
    /// A table with [`Self::stacked_below`] keeps that threshold's form and
    /// ignores this.
    #[must_use]
    pub const fn stacking(mut self, fit: TableFit) -> Self {
        self.stacking = Some(fit);
        self
    }

    /// Append a row of cells, one per item.
    #[must_use]
    pub fn row(mut self, cells: impl IntoIterator<Item = impl Into<Text>>) -> Self {
        self.rows.push(cells.into_iter().map(Into::into).collect());
        self
    }

    /// Append the rows of `other`, moved, not copied.
    #[cfg(feature = "view")]
    pub(crate) fn extend_rows(&mut self, other: Self) {
        self.rows.extend(other.rows);
    }

    /// The number of columns: the cells of the longest row, header row
    /// included.
    #[cfg(feature = "view")]
    pub(crate) fn width(&self) -> usize {
        self.rows
            .iter()
            .map(Vec::len)
            .chain([self.headers.len()])
            .max()
            .unwrap_or_default()
    }

    /// The header cells, empty for a table with no header row.
    #[must_use]
    pub fn headers(&self) -> &[Text] {
        &self.headers
    }

    /// The body rows, in the order appended.
    #[must_use]
    pub fn rows(&self) -> &[Vec<Text>] {
        &self.rows
    }

    /// The column set by [`Self::token_column`], if any.
    #[must_use]
    pub const fn token_column_index(&self) -> Option<usize> {
        self.token_column
    }

    /// The column set by [`Self::id_column`], if any.
    #[must_use]
    pub const fn id_column_index(&self) -> Option<usize> {
        self.id_column
    }

    /// Columns marked with [`Self::ellipsis_column`], in the order marked.
    #[must_use]
    pub fn ellipsis_columns(&self) -> &[usize] {
        &self.ellipsis_columns
    }

    /// Columns marked with [`Self::numeric_column`], in the order marked.
    #[must_use]
    pub fn numeric_columns(&self) -> &[usize] {
        &self.numeric_columns
    }

    /// The relative width share set for column `index` by
    /// [`Self::column_share`], if any.
    #[must_use]
    pub fn column_share_for(&self, index: usize) -> Option<NonZeroU16> {
        self.column_shares
            .iter()
            .find(|(column, _)| *column == index)
            .map(|(_, share)| *share)
    }

    /// The per-table body cell line cap set by [`Self::max_cell_lines`], if
    /// any. [`CellLineLimit::Unlimited`] explicitly disables any cap inherited
    /// from render options or the environment.
    #[must_use]
    pub const fn cell_line_limit(&self) -> Option<CellLineLimit> {
        self.max_cell_lines
    }

    /// The fit set by [`Self::stacking`], if any.
    #[must_use]
    pub const fn fit(&self) -> Option<TableFit> {
        self.stacking
    }

    /// The narrow-layout policy set by [`Self::stacked_below`], if any.
    #[must_use]
    pub const fn stacked(&self) -> Option<Stacked> {
        self.stacked_below
    }

    /// Whether the table has no body rows. A header row does not count.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

/// Wrapped body cell line cap policy for a [`Table`].
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum CellLineLimit {
    /// Wrap every body cell without cutting lines (the default).
    #[default]
    Unlimited,
    /// Keep at most this many wrapped lines per body cell, ending the final
    /// kept line with `…` when lines are cut.
    Lines(NonZeroU16),
}

impl CellLineLimit {
    /// Converts `Some(n)` into [`Self::Lines`] and `None` into
    /// [`Self::Unlimited`].
    #[must_use]
    pub const fn from_option(limit: Option<NonZeroU16>) -> Self {
        match limit {
            Some(lines) => Self::Lines(lines),
            None => Self::Unlimited,
        }
    }

    /// Converts [`Self::Lines`] into `Some(n)` and [`Self::Unlimited`] into
    /// `None`.
    #[must_use]
    pub const fn into_option(self) -> Option<NonZeroU16> {
        match self {
            Self::Unlimited => None,
            Self::Lines(lines) => Some(lines),
        }
    }
}

/// What a [`Table`] does when its columns, each at its floor, do not fit the
/// width.
///
/// A table sets it with [`Table::stacking`], a consumer with the render
/// options, and a user with `CTL_CORE_TABLE_FIT`, whose values are the names
/// `stack` and `wrap`. A level that sets nothing leaves it to the next, and
/// the last default is [`TableFit::Stack`].
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum TableFit {
    /// Draw each row as a record: its first cell as a title, then one line
    /// of header and value for each other column. A table with no header
    /// draws each row as its first cell over the others.
    #[default]
    Stack,
    /// Keep the grid at its column floors and let it run past the width, as
    /// an unframed table does when its words do not fit.
    Wrap,
}

/// When a [`Table`] stacks its rows, and how many cells form each label.
///
/// Read it from [`Table::stacked`]; [`Table::stacked_below`] sets it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Stacked {
    width: u16,
    label_columns: usize,
}

impl Stacked {
    /// The width, in cells, below which rows stack.
    #[must_use]
    pub const fn width(self) -> u16 {
        self.width
    }

    /// The number of leading cells that form a stacked row's label.
    #[must_use]
    pub const fn label_columns(self) -> usize {
        self.label_columns
    }
}
