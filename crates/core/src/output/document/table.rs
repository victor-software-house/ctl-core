//! Semantic table block, typed column definitions, compile-time arity-checked
//! builders, and per-table layout overrides.

use std::array;
use std::num::NonZeroU16;

use bok::EnumStr;

use super::{Block, Role, Text};

/// Typed specification for one column of a [`Table`].
///
/// Declaring role, alignment, overflow, and relative width share directly on
/// each `Column` keeps column semantics beside the header instead of relying on
/// numeric column indices.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Column {
    header: Text,
    role: Option<Role>,
    ellipsis: bool,
    numeric: bool,
    share: Option<NonZeroU16>,
}

impl Column {
    /// Build a plain text column titled `header`.
    #[must_use]
    pub fn text(header: impl Into<Text>) -> Self {
        Self {
            header: header.into(),
            ..Self::default()
        }
    }

    /// Build a column with no header text, for use in [`Table::headless`].
    #[must_use]
    pub const fn untitled() -> Self {
        Self {
            header: Text::new(),
            role: None,
            ellipsis: false,
            numeric: false,
            share: None,
        }
    }

    /// Build a column titled `header` whose plain cells take [`Role::Code`].
    #[must_use]
    pub fn code(header: impl Into<Text>) -> Self {
        Self::text(header).role(Role::Code)
    }

    /// Build a column titled `header` whose plain cells take [`Role::Id`].
    #[must_use]
    pub fn id(header: impl Into<Text>) -> Self {
        Self::text(header).role(Role::Id)
    }

    /// Build a right-aligned numeric column titled `header`.
    #[must_use]
    pub fn numeric(header: impl Into<Text>) -> Self {
        Self::text(header).right_aligned()
    }

    /// Assign `role` to plain body cells in this column.
    #[must_use]
    pub const fn role(mut self, role: Role) -> Self {
        self.role = Some(role);
        self
    }

    /// Mark this column as right-aligned numeric data so values line up on
    /// their last digit.
    #[must_use]
    pub const fn right_aligned(mut self) -> Self {
        self.numeric = true;
        self
    }

    /// Allow cells in this column to truncate to one line ending in `…` when
    /// width runs short.
    ///
    /// Leave columns unmarked by default so every cell wraps whole and nothing
    /// is lost. Never mark copyable values such as URLs or paths.
    #[must_use]
    pub const fn ellipsis(mut self) -> Self {
        self.ellipsis = true;
        self
    }

    /// Set this column's relative width share when the table narrows, replacing
    /// render options and `CTL_CORE_COLUMN_SHARES` for this column.
    #[must_use]
    pub const fn share(mut self, share: NonZeroU16) -> Self {
        self.share = Some(share);
        self
    }

    /// Header text for this column.
    #[must_use]
    pub const fn header(&self) -> &Text {
        &self.header
    }

    /// Explicit role for plain cells in this column, if set.
    #[must_use]
    pub const fn cell_role(&self) -> Option<Role> {
        self.role
    }

    /// Whether cells in this column may truncate with `…`.
    #[must_use]
    pub const fn is_ellipsis(&self) -> bool {
        self.ellipsis
    }

    /// Whether this column aligns right as numeric data.
    #[must_use]
    pub const fn is_numeric(&self) -> bool {
        self.numeric
    }

    /// Relative width share set on this column, if any.
    #[must_use]
    pub const fn width_share(&self) -> Option<NonZeroU16> {
        self.share
    }
}

impl From<&str> for Column {
    fn from(value: &str) -> Self {
        Self::text(value)
    }
}

impl From<String> for Column {
    fn from(value: String) -> Self {
        Self::text(value)
    }
}

impl From<Text> for Column {
    fn from(value: Text) -> Self {
        Self::text(value)
    }
}

/// Converts a compile-time-checked row of exactly `N` cells into `[Text; N]`.
///
/// Implemented for fixed arrays `[T; N]` and heterogeneous tuples of length 1
/// through 12 so rows can freely mix `&str`, `String`, and rich [`Text`] cells
/// while still failing to compile on column-count mismatches.
pub trait IntoRow<const N: usize> {
    /// Convert this row into exactly `N` semantic [`Text`] cells.
    fn into_row(self) -> [Text; N];
}

impl<T: Into<Text>, const N: usize> IntoRow<N> for [T; N] {
    fn into_row(self) -> [Text; N] {
        self.map(Into::into)
    }
}

macro_rules! impl_into_row_tuple {
    ($n:literal => $($ty:ident : $idx:tt),+) => {
        impl<$($ty: Into<Text>),+> IntoRow<$n> for ($($ty,)+) {
            fn into_row(self) -> [Text; $n] {
                [$(self.$idx.into()),+]
            }
        }
    };
}

impl_into_row_tuple!(1 => T0: 0);
impl_into_row_tuple!(2 => T0: 0, T1: 1);
impl_into_row_tuple!(3 => T0: 0, T1: 1, T2: 2);
impl_into_row_tuple!(4 => T0: 0, T1: 1, T2: 2, T3: 3);
impl_into_row_tuple!(5 => T0: 0, T1: 1, T2: 2, T3: 3, T4: 4);
impl_into_row_tuple!(6 => T0: 0, T1: 1, T2: 2, T3: 3, T4: 4, T5: 5);
impl_into_row_tuple!(7 => T0: 0, T1: 1, T2: 2, T3: 3, T4: 4, T5: 5, T6: 6);
impl_into_row_tuple!(8 => T0: 0, T1: 1, T2: 2, T3: 3, T4: 4, T5: 5, T6: 6, T7: 7);
impl_into_row_tuple!(9 => T0: 0, T1: 1, T2: 2, T3: 3, T4: 4, T5: 5, T6: 6, T7: 7, T8: 8);
impl_into_row_tuple!(10 => T0: 0, T1: 1, T2: 2, T3: 3, T4: 4, T5: 5, T6: 6, T7: 7, T8: 8, T9: 9);
impl_into_row_tuple!(11 => T0: 0, T1: 1, T2: 2, T3: 3, T4: 4, T5: 5, T6: 6, T7: 7, T8: 8, T9: 9, T10: 10);
impl_into_row_tuple!(12 => T0: 0, T1: 1, T2: 2, T3: 3, T4: 4, T5: 5, T6: 6, T7: 7, T8: 8, T9: 9, T10: 10, T11: 11);

/// Compile-time arity-checked builder for a [`Table`] of exactly `N` columns.
///
/// Returned by [`Table::new`] and [`Table::headless`]. Converts directly into
/// [`Table`] or [`Block`], so [`Document::table`](super::Document::table)
/// accepts it without calling [`Self::build`].
///
/// ```
/// use ctl_core::document::{Column, Role, Table};
///
/// let table: Table = Table::new([
///     Column::id("id"),
///     Column::text("title"),
///     Column::numeric("age"),
/// ])
/// .rows([
///     ("A-1", "Ship the release", "3"),
///     ("A-2", "Verify packslip", "1"),
/// ])
/// .into();
/// assert_eq!(table.rows().len(), 2);
/// assert_eq!(table.cell_role_for(0), Some(Role::Id));
/// ```
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TableBuilder<const N: usize> {
    inner: Table,
}

impl<const N: usize> TableBuilder<N> {
    /// Set a default [`Role`] for plain body cells in every column that does
    /// not declare its own role on its [`Column`].
    #[must_use]
    pub const fn cell_role(mut self, role: Role) -> Self {
        self.inner.default_cell_role = Some(role);
        self
    }

    /// Append one row of exactly `N` cells. Accepts a tuple `(a, b, ...)` (so
    /// cells may mix `&str`, `String`, and [`Text`]) or an array `[a, b, ...]`.
    #[must_use]
    pub fn row(mut self, cells: impl IntoRow<N>) -> Self {
        self.inner.rows.push(cells.into_row().into());
        self
    }

    /// Append every row yielded by `rows`, each checked at compile time to have
    /// exactly `N` cells.
    #[must_use]
    pub fn rows<R: IntoRow<N>>(mut self, rows: impl IntoIterator<Item = R>) -> Self {
        self.inner
            .rows
            .extend(rows.into_iter().map(|row| row.into_row().into()));
        self
    }

    /// Limit each body cell of this table to at most `limit` wrapped lines, in
    /// place of render options and `CTL_CORE_MAX_CELL_LINES`.
    #[must_use]
    pub const fn max_cell_lines(mut self, limit: Option<NonZeroU16>) -> Self {
        self.inner.max_cell_lines = Some(CellLineLimit::from_option(limit));
        self
    }

    /// Stack each row when the available width is below `width` cells.
    ///
    /// The first `label_columns` cells of a row form its label line in
    /// [`Role::Code`]. The remaining cells form the indented description under
    /// it.
    #[must_use]
    pub const fn stacked_below(mut self, width: u16, label_columns: usize) -> Self {
        self.inner.stacked_below = Some(Stacked {
            width,
            label_columns,
        });
        self
    }

    /// Set what this table does when its columns do not fit the width, in
    /// place of render options and `CTL_CORE_TABLE_FIT`.
    #[must_use]
    pub const fn stacking(mut self, fit: TableFit) -> Self {
        self.inner.stacking = Some(fit);
        self
    }

    /// Whether no body rows have been appended yet.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    /// Finalize into a concrete [`Table`].
    #[must_use]
    pub fn build(self) -> Table {
        self.inner
    }
}

impl<const N: usize> From<TableBuilder<N>> for Table {
    fn from(builder: TableBuilder<N>) -> Self {
        builder.inner
    }
}

impl<const N: usize> From<TableBuilder<N>> for Block {
    fn from(builder: TableBuilder<N>) -> Self {
        Self::Table(builder.inner)
    }
}

/// Rows of cells under an optional header row.
///
/// Prefer [`Table::new`] or [`Table::headless`] so the compiler derives the
/// column count once and checks every row's arity at compile time. Use
/// [`Table::dynamic`] or [`Table::dynamic_headless`] only when the column count
/// is decided at run time.
///
/// A table with no [`Self::stacked_below`] threshold renders with column
/// floors, and stacks its rows as records when it cannot fit, as
/// `RenderOptions::table_fit` and [`Self::stacking`] decide. Every cell wraps
/// inside its column by default so nothing is lost.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Table {
    columns: Vec<Column>,
    headers: Vec<Text>,
    rows: Vec<Vec<Text>>,
    default_cell_role: Option<Role>,
    stacked_below: Option<Stacked>,
    stacking: Option<TableFit>,
    max_cell_lines: Option<CellLineLimit>,
}

impl Table {
    /// Start a compile-time arity-checked table with `N` titled columns.
    ///
    /// Pass either header strings (`Table::new(["Preset", "Directory"])`) or
    /// typed [`Column`] specs (`Table::new([Column::id("id"),
    /// Column::text("title")])`).
    #[must_use]
    #[expect(
        clippy::new_ret_no_self,
        reason = "Table::new returns TableBuilder<N> for compile-time column arity checking and converts directly into Table"
    )]
    pub fn new<C: Into<Column>, const N: usize>(columns: [C; N]) -> TableBuilder<N> {
        let columns: Vec<Column> = columns.into_iter().map(Into::into).collect();
        let headers: Vec<Text> = columns.iter().map(|col| col.header.clone()).collect();
        TableBuilder {
            inner: Self {
                columns,
                headers,
                ..Self::default()
            },
        }
    }

    /// Start a compile-time arity-checked table with `N` columns and no header
    /// row.
    #[must_use]
    pub fn headless<C: Into<Column>, const N: usize>(columns: [C; N]) -> TableBuilder<N> {
        let columns: Vec<Column> = columns.into_iter().map(Into::into).collect();
        TableBuilder {
            inner: Self {
                columns,
                headers: Vec::new(),
                ..Self::default()
            },
        }
    }

    /// Start a compile-time arity-checked table with `N` untitled columns and
    /// no header row.
    #[must_use]
    pub fn plain<const N: usize>() -> TableBuilder<N> {
        Self::headless(array::from_fn(|_| Column::untitled()))
    }

    /// Start a table whose column count is decided at run time.
    #[must_use]
    pub fn dynamic(columns: impl IntoIterator<Item = impl Into<Column>>) -> Self {
        let columns: Vec<Column> = columns.into_iter().map(Into::into).collect();
        let headers: Vec<Text> = columns.iter().map(|col| col.header.clone()).collect();
        Self {
            columns,
            headers,
            ..Self::default()
        }
    }

    /// Start a headerless table whose column count is decided at run time.
    #[must_use]
    pub fn dynamic_headless() -> Self {
        Self::default()
    }

    /// Set a default [`Role`] for plain body cells in every column that does
    /// not declare its own role on its [`Column`].
    #[must_use]
    pub const fn cell_role(mut self, role: Role) -> Self {
        self.default_cell_role = Some(role);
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
    /// are drawn as [`Role::Code`].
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

    /// Append a row of cells to a dynamically sized table.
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
            .chain([self.headers.len(), self.columns.len()])
            .max()
            .unwrap_or_default()
    }

    /// Column specifications in declaration order.
    #[must_use]
    pub fn columns(&self) -> &[Column] {
        &self.columns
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

    /// Effective default [`Role`] for plain body cells in column `index`.
    #[must_use]
    pub fn cell_role_for(&self, index: usize) -> Option<Role> {
        self.columns
            .get(index)
            .and_then(Column::cell_role)
            .or(self.default_cell_role)
    }

    /// Whether column `index` allows ellipsis truncation.
    #[must_use]
    pub fn is_ellipsis_column(&self, index: usize) -> bool {
        self.columns.get(index).is_some_and(Column::is_ellipsis)
    }

    /// Whether column `index` is right-aligned numeric data.
    #[must_use]
    pub fn is_numeric_column(&self, index: usize) -> bool {
        self.columns.get(index).is_some_and(Column::is_numeric)
    }

    /// The relative width share set for column `index`, if any.
    #[must_use]
    pub fn column_share_for(&self, index: usize) -> Option<NonZeroU16> {
        self.columns.get(index).and_then(Column::width_share)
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
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, EnumStr)]
#[bok(copy, trim)]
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
    /// The width threshold below which rows stack, in cells.
    #[must_use]
    pub const fn width(self) -> u16 {
        self.width
    }

    /// How many leading cells of each row form its label line.
    #[must_use]
    pub const fn label_columns(self) -> usize {
        self.label_columns
    }
}
