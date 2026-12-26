//! Render semantic documents through the ctl-layout widgets.
//!
//! A [`Document`] becomes a tree of widgets, one per block:
//!
//! - [`Fields`] becomes a record, and [`Table`] a table.
//! - A [`Section`] becomes its heading over its body.
//! - A [`Notice`] and every paragraph become styled text.
//! - A rule stays a rule, and verbatim text keeps its own lines.
//!
//! The [`Theme`] turns each [`Role`] into a style on the way, so the widgets
//! never see a role. The widgets lay the document out as plain lines of styled
//! spans. Escape sequences are added only when ctl-term's encoder writes the
//! lines.

#[cfg(feature = "help")]
use std::io::{self, Error as IoError};
use std::num::NonZeroU16;

pub use ctl_layout::{Frame, RecordStyle, RowSeparation, WidthBalance};
#[cfg(any(feature = "view", feature = "help"))]
use ctl_term::{Console, DetectOptions};
#[cfg(feature = "view")]
use ctl_term::{Encoder, Hyperlinks};
#[cfg(feature = "view")]
use ctl_text::{Context, Renderable};

#[cfg(feature = "highlight")]
mod highlight;
#[cfg(feature = "prompt-core")]
pub mod prompt;
mod table_options;
pub(crate) mod theme;
mod widgets;
#[cfg(feature = "view")]
pub(crate) use table_options::EnvChoice;
#[cfg(feature = "app")]
pub(crate) use table_options::env_choice_warnings;
use table_options::{env_cells, env_column_shares, env_max_cell_lines};
#[cfg(feature = "app")]
use table_options::{env_cells_warnings, env_column_shares_warnings, env_max_cell_lines_warnings};
pub(crate) use table_options::{env_choice, process_env};
use widgets::Renderer;

use crate::color::ColorMode;
use crate::document::Document;
pub use crate::document::{CellLineLimit, TableFit};
#[cfg(doc)]
use crate::document::{Fields, Notice, Role, Section, Table};
use crate::theme::Theme;

/// Default cells reserved from an automatically detected terminal width.
#[cfg(any(feature = "view", feature = "help"))]
pub const DEFAULT_COLUMN_BUFFER: u16 = ctl_term::DEFAULT_COLUMN_BUFFER;
/// The environment variable that sets the automatic-width buffer, in cells,
/// when the CLI has not: `CTL_CORE_COLUMN_BUFFER`.
#[cfg(any(feature = "view", feature = "help"))]
pub const DEFAULT_COLUMN_BUFFER_ENV: &str = "CTL_CORE_COLUMN_BUFFER";
/// The ordered list of variables read for the automatic-width buffer, holding
/// only [`DEFAULT_COLUMN_BUFFER_ENV`].
#[cfg(any(feature = "view", feature = "help"))]
pub const DEFAULT_COLUMN_BUFFER_ENVS: &[&str] = &[DEFAULT_COLUMN_BUFFER_ENV];
/// Default floor for an automatically detected effective width.
#[cfg(any(feature = "view", feature = "help"))]
pub const DEFAULT_MINIMUM_AUTOMATIC_WIDTH: u16 = ctl_term::DEFAULT_MINIMUM_WIDTH;
/// Width used when neither the terminal nor `COLUMNS` gives one.
pub const DEFAULT_FALLBACK_WIDTH: u16 = ctl_term::DEFAULT_FALLBACK_WIDTH;
/// The environment variable that sets the record style when the CLI has not:
/// `CTL_CORE_RECORD_STYLE`. Its values are the [`RecordStyle`] names
/// `keys-right`, `keys-left`, and `boxed`.
pub const DEFAULT_RECORD_STYLE_ENV: &str = "CTL_CORE_RECORD_STYLE";
/// The ordered list of variables read for the record style, holding only
/// [`DEFAULT_RECORD_STYLE_ENV`].
pub const DEFAULT_RECORD_STYLE_ENVS: &[&str] = &[DEFAULT_RECORD_STYLE_ENV];
/// The environment variable that sets the table frame when the CLI has not:
/// `CTL_CORE_LIST_STYLE`. Its values are the [`Frame`] names `grid`,
/// `header-rule`, and `plain`.
pub const DEFAULT_LIST_STYLE_ENV: &str = "CTL_CORE_LIST_STYLE";
/// The ordered list of variables read for the table frame, holding only
/// [`DEFAULT_LIST_STYLE_ENV`].
pub const DEFAULT_LIST_STYLE_ENVS: &[&str] = &[DEFAULT_LIST_STYLE_ENV];
/// The environment variable that sets the row separation when the CLI has not:
/// `CTL_CORE_ROW_SEPARATION`. Its values are the [`RowSeparation`] names
/// `none`, `rule`, and `blank`.
pub const DEFAULT_ROW_SEPARATION_ENV: &str = "CTL_CORE_ROW_SEPARATION";
/// The ordered list of variables read for the row separation, holding only
/// [`DEFAULT_ROW_SEPARATION_ENV`].
pub const DEFAULT_ROW_SEPARATION_ENVS: &[&str] = &[DEFAULT_ROW_SEPARATION_ENV];

/// The column floor when nothing sets one, in cells.
const DEFAULT_COLUMN_FLOOR: u16 = 8;
/// The environment variable that sets the column floor when the CLI has not:
/// `CTL_CORE_COLUMN_FLOOR`, a whole number of cells. `0` turns the floor off.
pub const DEFAULT_COLUMN_FLOOR_ENV: &str = "CTL_CORE_COLUMN_FLOOR";
/// The ordered list of variables read for the column floor, holding only
/// [`DEFAULT_COLUMN_FLOOR_ENV`].
pub const DEFAULT_COLUMN_FLOOR_ENVS: &[&str] = &[DEFAULT_COLUMN_FLOOR_ENV];
/// The environment variable that sets the table fit when the CLI has not:
/// `CTL_CORE_TABLE_FIT`. Its values are the [`TableFit`] names `stack` and
/// `wrap`.
pub const DEFAULT_TABLE_FIT_ENV: &str = "CTL_CORE_TABLE_FIT";
/// The ordered list of variables read for the table fit, holding only
/// [`DEFAULT_TABLE_FIT_ENV`].
pub const DEFAULT_TABLE_FIT_ENVS: &[&str] = &[DEFAULT_TABLE_FIT_ENV];
/// The environment variable that sets the table width balance when the CLI has
/// not: `CTL_CORE_TABLE_BALANCE`. Its values are the [`WidthBalance`] names
/// `widest-first` and `proportional`.
pub const DEFAULT_TABLE_BALANCE_ENV: &str = "CTL_CORE_TABLE_BALANCE";
/// The ordered list of variables read for the table width balance, holding only
/// [`DEFAULT_TABLE_BALANCE_ENV`].
pub const DEFAULT_TABLE_BALANCE_ENVS: &[&str] = &[DEFAULT_TABLE_BALANCE_ENV];
/// The environment variable that sets relative column width shares when the CLI
/// has not: `CTL_CORE_COLUMN_SHARES`, comma-separated positive integers such as
/// `1,3,1`.
pub const DEFAULT_COLUMN_SHARES_ENV: &str = "CTL_CORE_COLUMN_SHARES";
/// The ordered list of variables read for column width shares, holding only
/// [`DEFAULT_COLUMN_SHARES_ENV`].
pub const DEFAULT_COLUMN_SHARES_ENVS: &[&str] = &[DEFAULT_COLUMN_SHARES_ENV];
/// The environment variable that caps wrapped body cell lines when the CLI has
/// not: `CTL_CORE_MAX_CELL_LINES`, a whole number of lines (`0` disables the
/// cap).
pub const DEFAULT_MAX_CELL_LINES_ENV: &str = "CTL_CORE_MAX_CELL_LINES";
/// The ordered list of variables read for the wrapped-cell line limit, holding
/// only [`DEFAULT_MAX_CELL_LINES_ENV`].
pub const DEFAULT_MAX_CELL_LINES_ENVS: &[&str] = &[DEFAULT_MAX_CELL_LINES_ENV];
/// Default `nishiki` Shiki theme name used when syntax-highlighting
/// [`CodeBlock`](crate::document::CodeBlock) blocks.
#[cfg(feature = "highlight")]
pub const DEFAULT_SYNTAX_THEME: &str = "github-dark";
/// The environment variable that selects the `nishiki` syntax theme when the
/// CLI has not: `CTL_CORE_SYNTAX_THEME`. Set to `none` or `off` to disable
/// highlighting.
#[cfg(feature = "highlight")]
pub const DEFAULT_SYNTAX_THEME_ENV: &str = "CTL_CORE_SYNTAX_THEME";
/// The ordered list of variables read for the syntax theme, holding only
/// [`DEFAULT_SYNTAX_THEME_ENV`].
#[cfg(feature = "highlight")]
pub const DEFAULT_SYNTAX_THEME_ENVS: &[&str] = &[DEFAULT_SYNTAX_THEME_ENV];

/// Syntax theme override state stored inside [`RenderOptions`].
#[cfg(feature = "highlight")]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SyntaxThemeChoice {
    EnvOrDefault,
    Disabled,
    Named(&'static str),
}

/// How a document renders: colour mode, width, theme, and styles.
///
/// A setter takes the name of its setting and returns the options changed.
/// The options have no getters, which would need the same names. A method that
/// reads the environment starts with `resolved_`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RenderOptions {
    color: ColorMode,
    theme: Theme,
    width: Option<u16>,
    #[cfg(any(feature = "view", feature = "help"))]
    automatic_width_buffer: Option<u16>,
    #[cfg(any(feature = "view", feature = "help"))]
    automatic_width_buffer_envs: &'static [&'static str],
    #[cfg(any(feature = "view", feature = "help"))]
    minimum_automatic_width: u16,
    fallback_width: Option<u16>,
    record_style: Option<RecordStyle>,
    record_style_envs: &'static [&'static str],
    frame: Option<Frame>,
    frame_envs: &'static [&'static str],
    row_separation: Option<RowSeparation>,
    row_separation_envs: &'static [&'static str],
    column_floor: Option<u16>,
    column_floor_envs: &'static [&'static str],
    table_fit: Option<TableFit>,
    table_fit_envs: &'static [&'static str],
    table_balance: Option<WidthBalance>,
    table_balance_envs: &'static [&'static str],
    column_shares: Option<&'static [NonZeroU16]>,
    column_shares_envs: &'static [&'static str],
    max_cell_lines: Option<CellLineLimit>,
    max_cell_lines_envs: &'static [&'static str],
    #[cfg(feature = "highlight")]
    syntax_theme: SyntaxThemeChoice,
    #[cfg(feature = "highlight")]
    syntax_theme_envs: &'static [&'static str],
}

impl RenderOptions {
    /// Build options with [`DEFAULT_FALLBACK_WIDTH`] when no width is
    /// detected. Record style, table frame, row separation, column floor,
    /// table fit, width balance, column shares, and wrapped-cell line limit
    /// read their default environment variables unless the CLI sets them.
    /// Roles are drawn in [`Theme::default`].
    ///
    /// With `view` or `help`, the width is detected for the stream written,
    /// with a buffer of `DEFAULT_COLUMN_BUFFER` cells and
    /// `DEFAULT_COLUMN_BUFFER_ENV` as the user's override.
    #[must_use]
    pub const fn new(color: ColorMode) -> Self {
        Self {
            color,
            theme: Theme::new(),
            width: None,
            #[cfg(any(feature = "view", feature = "help"))]
            automatic_width_buffer: None,
            #[cfg(any(feature = "view", feature = "help"))]
            automatic_width_buffer_envs: DEFAULT_COLUMN_BUFFER_ENVS,
            #[cfg(any(feature = "view", feature = "help"))]
            minimum_automatic_width: DEFAULT_MINIMUM_AUTOMATIC_WIDTH,
            fallback_width: Some(DEFAULT_FALLBACK_WIDTH),
            record_style: None,
            record_style_envs: DEFAULT_RECORD_STYLE_ENVS,
            frame: None,
            frame_envs: DEFAULT_LIST_STYLE_ENVS,
            row_separation: None,
            row_separation_envs: DEFAULT_ROW_SEPARATION_ENVS,
            column_floor: None,
            column_floor_envs: DEFAULT_COLUMN_FLOOR_ENVS,
            table_fit: None,
            table_fit_envs: DEFAULT_TABLE_FIT_ENVS,
            table_balance: None,
            table_balance_envs: DEFAULT_TABLE_BALANCE_ENVS,
            column_shares: None,
            column_shares_envs: DEFAULT_COLUMN_SHARES_ENVS,
            max_cell_lines: None,
            max_cell_lines_envs: DEFAULT_MAX_CELL_LINES_ENVS,
            #[cfg(feature = "highlight")]
            syntax_theme: SyntaxThemeChoice::EnvOrDefault,
            #[cfg(feature = "highlight")]
            syntax_theme_envs: DEFAULT_SYNTAX_THEME_ENVS,
        }
    }

    /// Write colour as `color` says, in place of the mode given to
    /// [`Self::new`].
    #[must_use]
    pub const fn color(mut self, color: ColorMode) -> Self {
        self.color = color;
        self
    }

    /// Draw each [`Role`] in the style `theme` gives it, in place of
    /// [`Theme::default`]. Colour is still the colour mode's choice:
    /// [`ColorMode::Never`] writes no style.
    #[must_use]
    pub const fn theme(mut self, theme: Theme) -> Self {
        self.theme = theme;
        self
    }

    /// Frame [`Fields`] records in `style`. This beats the environment.
    #[must_use]
    pub const fn record_style(mut self, style: RecordStyle) -> Self {
        self.record_style = Some(style);
        self
    }

    /// Set the frame every [`Table`] draws to `frame`. This beats the
    /// environment.
    #[must_use]
    pub const fn frame(mut self, frame: Frame) -> Self {
        self.frame = Some(frame);
        self
    }

    /// Separate [`Table`] rows with `separation`. This beats the environment.
    #[must_use]
    pub const fn row_separation(mut self, separation: RowSeparation) -> Self {
        self.row_separation = Some(separation);
        self
    }

    /// Set the column floor of every [`Table`] to `cells`: no column narrows
    /// below the larger of its header width and `cells`, and the floor is
    /// never more than the column's natural width. `0` turns the floor off, so
    /// a column goes down to the limit its overflow sets. The default is 8.
    /// This beats the environment.
    ///
    /// A table with [`Table::stacked_below`] has no floor.
    #[must_use]
    pub const fn column_floor(mut self, cells: u16) -> Self {
        self.column_floor = Some(cells);
        self
    }

    /// Set what every [`Table`] does when its columns at their floors do not
    /// fit the width, unless the table sets it with [`Table::stacking`]. This
    /// beats the environment. The default is [`TableFit::Stack`].
    #[must_use]
    pub const fn table_fit(mut self, fit: TableFit) -> Self {
        self.table_fit = Some(fit);
        self
    }

    /// Replace the ordered environment names read for the column floor.
    /// An empty slice disables lookup.
    #[must_use]
    pub const fn column_floor_envs(mut self, names: &'static [&'static str]) -> Self {
        self.column_floor_envs = names;
        self
    }

    /// Replace the ordered environment names read for the table fit.
    /// An empty slice disables lookup.
    #[must_use]
    pub const fn table_fit_envs(mut self, names: &'static [&'static str]) -> Self {
        self.table_fit_envs = names;
        self
    }

    /// Set how every [`Table`] shares available width across shrinkable
    /// columns when natural widths exceed the width. This beats the
    /// environment. The default is [`WidthBalance::WidestFirst`].
    #[must_use]
    pub const fn table_balance(mut self, balance: WidthBalance) -> Self {
        self.table_balance = Some(balance);
        self
    }

    /// Replace the ordered environment names read for the table width balance.
    /// An empty slice disables lookup.
    #[must_use]
    pub const fn table_balance_envs(mut self, names: &'static [&'static str]) -> Self {
        self.table_balance_envs = names;
        self
    }

    /// Set default relative width shares by column index for every [`Table`],
    /// unless a table overrides a column with
    /// [`Column::share`](crate::document::Column::share). This
    /// beats the environment. Columns beyond the slice default to `1`.
    #[must_use]
    pub const fn column_shares(mut self, shares: &'static [NonZeroU16]) -> Self {
        self.column_shares = Some(shares);
        self
    }

    /// Replace the ordered environment names read for column width shares.
    /// An empty slice disables lookup.
    #[must_use]
    pub const fn column_shares_envs(mut self, names: &'static [&'static str]) -> Self {
        self.column_shares_envs = names;
        self
    }

    /// Limit each wrapped body cell of every [`Table`] to at most `limit`
    /// lines, unless the table overrides it with [`Table::max_cell_lines`].
    /// `None` explicitly disables capping even when `CTL_CORE_MAX_CELL_LINES`
    /// is set. This beats the environment.
    #[must_use]
    pub const fn max_cell_lines(mut self, limit: Option<NonZeroU16>) -> Self {
        self.max_cell_lines = Some(CellLineLimit::from_option(limit));
        self
    }

    /// Replace the ordered environment names read for the wrapped-cell line
    /// limit. An empty slice disables lookup.
    #[must_use]
    pub const fn max_cell_lines_envs(mut self, names: &'static [&'static str]) -> Self {
        self.max_cell_lines_envs = names;
        self
    }

    /// Select the `nishiki` syntax theme used to highlight
    /// [`CodeBlock`](crate::document::CodeBlock) blocks in pretty output, or
    /// `None` to disable highlighting. This beats the environment.
    #[cfg(feature = "highlight")]
    #[must_use]
    pub const fn syntax_theme(mut self, theme: Option<&'static str>) -> Self {
        self.syntax_theme = match theme {
            Some(name) => SyntaxThemeChoice::Named(name),
            None => SyntaxThemeChoice::Disabled,
        };
        self
    }

    /// Replace the ordered environment names read for the syntax theme. An
    /// empty slice disables lookup.
    #[cfg(feature = "highlight")]
    #[must_use]
    pub const fn syntax_theme_envs(mut self, names: &'static [&'static str]) -> Self {
        self.syntax_theme_envs = names;
        self
    }

    /// Replace the ordered environment names read for the record style.
    /// An empty slice disables lookup.
    #[must_use]
    pub const fn record_style_envs(mut self, names: &'static [&'static str]) -> Self {
        self.record_style_envs = names;
        self
    }

    /// Replace the ordered environment names read for the table frame.
    /// An empty slice disables lookup.
    #[must_use]
    pub const fn frame_envs(mut self, names: &'static [&'static str]) -> Self {
        self.frame_envs = names;
        self
    }

    /// Replace the ordered environment names read for the row separation.
    /// An empty slice disables lookup.
    #[must_use]
    pub const fn row_separation_envs(mut self, names: &'static [&'static str]) -> Self {
        self.row_separation_envs = names;
        self
    }

    /// Force an explicit width. Use it in tests and wherever no terminal
    /// decides the width.
    #[must_use]
    pub const fn width(mut self, width: u16) -> Self {
        self.width = Some(width);
        self
    }

    /// Override the automatic-width buffer. Zero explicitly disables it.
    /// Explicit [`Self::width`] remains exact regardless of this value.
    #[cfg(any(feature = "view", feature = "help"))]
    #[must_use]
    pub const fn automatic_width_buffer(mut self, cells: u16) -> Self {
        self.automatic_width_buffer = Some(cells);
        self
    }

    /// Replace the ordered environment names that set the buffer.
    /// Pass aliases in precedence order or an empty slice to disable lookup.
    #[cfg(any(feature = "view", feature = "help"))]
    #[must_use]
    pub const fn automatic_width_buffer_envs(mut self, names: &'static [&'static str]) -> Self {
        self.automatic_width_buffer_envs = names;
        self
    }

    /// Set the floor for automatically detected effective widths.
    #[cfg(any(feature = "view", feature = "help"))]
    #[must_use]
    pub const fn minimum_automatic_width(mut self, cells: u16) -> Self {
        self.minimum_automatic_width = cells;
        self
    }

    /// Lay out to `width` when neither the terminal nor `COLUMNS` gives one.
    /// `None` renders tables at their natural width instead. This does not
    /// touch the minimum automatic width, which applies only to a detected
    /// width.
    #[must_use]
    pub const fn fallback_width(mut self, width: Option<u16>) -> Self {
        self.fallback_width = width;
        self
    }

    /// Take the theme, record style, table frame, row separation, column
    /// floor, table fit, and the variables they read from `styles`. Colour and
    /// width stay as they are.
    #[cfg(feature = "view")]
    #[must_use]
    pub(crate) const fn styles(mut self, styles: Self) -> Self {
        self.theme = styles.theme;
        self.record_style = styles.record_style;
        self.record_style_envs = styles.record_style_envs;
        self.frame = styles.frame;
        self.frame_envs = styles.frame_envs;
        self.row_separation = styles.row_separation;
        self.row_separation_envs = styles.row_separation_envs;
        self.column_floor = styles.column_floor;
        self.column_floor_envs = styles.column_floor_envs;
        self.table_fit = styles.table_fit;
        self.table_fit_envs = styles.table_fit_envs;
        self.table_balance = styles.table_balance;
        self.table_balance_envs = styles.table_balance_envs;
        self.column_shares = styles.column_shares;
        self.column_shares_envs = styles.column_shares_envs;
        self.max_cell_lines = styles.max_cell_lines;
        self.max_cell_lines_envs = styles.max_cell_lines_envs;
        #[cfg(feature = "highlight")]
        {
            self.syntax_theme = styles.syntax_theme;
            self.syntax_theme_envs = styles.syntax_theme_envs;
        }
        self
    }

    /// Record framing: the CLI's choice, then the environment, then the
    /// default. It reads the process environment.
    #[must_use]
    pub fn resolved_record_style(self) -> RecordStyle {
        self.record_style_with(process_env)
    }

    /// Table frame: the CLI's choice, then the environment, then the
    /// default. It reads the process environment.
    #[must_use]
    pub fn resolved_frame(self) -> Frame {
        self.frame_with(process_env)
    }

    /// Row separation: the CLI's choice, then the environment, then the
    /// default. It reads the process environment.
    #[must_use]
    pub fn resolved_row_separation(self) -> RowSeparation {
        self.row_separation_with(process_env)
    }

    /// Column floor, in cells: the CLI's choice, then the environment, then
    /// 8. It reads the process environment.
    #[must_use]
    pub fn resolved_column_floor(self) -> u16 {
        self.column_floor_with(process_env)
    }

    /// Table fit: the CLI's choice, then the environment, then
    /// [`TableFit::Stack`]. It reads the process environment.
    #[must_use]
    pub fn resolved_table_fit(self) -> TableFit {
        self.table_fit_with(process_env)
    }

    /// Table width balance: the CLI's choice, then the environment, then
    /// [`WidthBalance::WidestFirst`]. It reads the process environment.
    #[must_use]
    pub fn resolved_table_balance(self) -> WidthBalance {
        self.table_balance_with(process_env)
    }

    /// Column width shares: the CLI's choice, then the environment, then empty
    /// (every column uses share `1`). It reads the process environment.
    #[must_use]
    pub fn resolved_column_shares(self) -> Vec<NonZeroU16> {
        self.column_shares_with(process_env)
    }

    /// Wrapped body cell line cap: the CLI's choice, then the environment, then
    /// `None` (unlimited wrap). It reads the process environment.
    #[must_use]
    pub fn resolved_max_cell_lines(self) -> Option<NonZeroU16> {
        self.max_cell_lines_with(process_env)
    }

    /// Resolved `nishiki` syntax theme name: the CLI's choice, then the
    /// environment, then [`DEFAULT_SYNTAX_THEME`]. Returns `None` when
    /// highlighting is explicitly disabled (`None` or `none`/`off`).
    #[cfg(feature = "highlight")]
    #[must_use]
    pub fn resolved_syntax_theme(self) -> Option<String> {
        self.syntax_theme_with(process_env)
    }

    #[cfg(feature = "highlight")]
    fn syntax_theme_with(self, value: impl Fn(&str) -> Option<String>) -> Option<String> {
        match self.syntax_theme {
            SyntaxThemeChoice::Named(name) => return Some(name.to_owned()),
            SyntaxThemeChoice::Disabled => return None,
            SyntaxThemeChoice::EnvOrDefault => {}
        }
        for name in self.syntax_theme_envs {
            if let Some(raw) = value(name) {
                let trimmed = raw.trim();
                if trimmed.eq_ignore_ascii_case("none") || trimmed.eq_ignore_ascii_case("off") {
                    return None;
                }
                if !trimmed.is_empty() {
                    return Some(trimmed.to_owned());
                }
            }
        }
        Some(DEFAULT_SYNTAX_THEME.to_owned())
    }

    fn column_floor_with(self, value: impl Fn(&str) -> Option<String>) -> u16 {
        self.column_floor
            .or_else(|| env_cells(self.column_floor_envs, &value))
            .unwrap_or(DEFAULT_COLUMN_FLOOR)
    }

    fn table_fit_with(self, value: impl Fn(&str) -> Option<String>) -> TableFit {
        self.table_fit
            .or_else(|| env_choice(self.table_fit_envs, value))
            .unwrap_or_default()
    }

    fn table_balance_with(self, value: impl Fn(&str) -> Option<String>) -> WidthBalance {
        self.table_balance
            .or_else(|| env_choice(self.table_balance_envs, value))
            .unwrap_or_default()
    }

    fn column_shares_with(self, value: impl Fn(&str) -> Option<String>) -> Vec<NonZeroU16> {
        self.column_shares
            .map(<[NonZeroU16]>::to_vec)
            .or_else(|| env_column_shares(self.column_shares_envs, &value))
            .unwrap_or_default()
    }

    fn max_cell_lines_with(self, value: impl Fn(&str) -> Option<String>) -> Option<NonZeroU16> {
        self.max_cell_lines
            .or_else(|| env_max_cell_lines(self.max_cell_lines_envs, &value))
            .and_then(CellLineLimit::into_option)
    }

    fn record_style_with(self, value: impl Fn(&str) -> Option<String>) -> RecordStyle {
        self.record_style
            .or_else(|| env_choice(self.record_style_envs, value))
            .unwrap_or_default()
    }

    fn frame_with(self, value: impl Fn(&str) -> Option<String>) -> Frame {
        self.frame
            .or_else(|| env_choice(self.frame_envs, value))
            .unwrap_or_default()
    }

    fn row_separation_with(self, value: impl Fn(&str) -> Option<String>) -> RowSeparation {
        self.row_separation
            .or_else(|| env_choice(self.row_separation_envs, value))
            .unwrap_or_default()
    }

    /// One line per style variable whose value is not accepted. A style the
    /// CLI set never reads its variables, so it never warns.
    #[cfg(feature = "app")]
    pub(crate) fn style_env_warnings(self, value: impl Fn(&str) -> Option<String>) -> Vec<String> {
        let mut warnings = Vec::new();
        if self.record_style.is_none() {
            warnings.extend(env_choice_warnings::<RecordStyle>(
                self.record_style_envs,
                &value,
            ));
        }
        if self.frame.is_none() {
            warnings.extend(env_choice_warnings::<Frame>(self.frame_envs, &value));
        }
        if self.row_separation.is_none() {
            warnings.extend(env_choice_warnings::<RowSeparation>(
                self.row_separation_envs,
                &value,
            ));
        }
        if self.column_floor.is_none() {
            warnings.extend(env_cells_warnings(self.column_floor_envs, &value));
        }
        if self.table_fit.is_none() {
            warnings.extend(env_choice_warnings::<TableFit>(self.table_fit_envs, &value));
        }
        if self.table_balance.is_none() {
            warnings.extend(env_choice_warnings::<WidthBalance>(
                self.table_balance_envs,
                &value,
            ));
        }
        if self.column_shares.is_none() {
            warnings.extend(env_column_shares_warnings(self.column_shares_envs, &value));
        }
        if self.max_cell_lines.is_none() {
            warnings.extend(env_max_cell_lines_warnings(
                self.max_cell_lines_envs,
                &value,
            ));
        }
        warnings
    }

    /// The width policy as ctl-term's detection options: the explicit width,
    /// the buffer and its variables, the minimum, and the fallback.
    #[cfg(any(feature = "view", feature = "help"))]
    const fn detect_options(self) -> DetectOptions {
        let mut options = DetectOptions::new()
            .column_buffer_envs(self.automatic_width_buffer_envs)
            .minimum_width(self.minimum_automatic_width)
            .fallback_width(self.fallback_width);
        if let Some(width) = self.width {
            options = options.width(width);
        }
        if let Some(buffer) = self.automatic_width_buffer {
            options = options.column_buffer(buffer);
        }
        options
    }

    /// A writer for `stream` that decides colour and width for that stream:
    /// this colour mode, the process environment, and [`Self::detect_options`].
    #[cfg(any(feature = "view", feature = "help"))]
    fn console(self, stream: ctl_term::Stream) -> Console {
        Console::from_process(stream, self.color.into(), self.detect_options())
    }

    /// `document` as text in the colour and at the width decided for `stream`.
    #[cfg(feature = "view")]
    pub(crate) fn render_for(self, stream: ctl_term::Stream, document: &Document) -> String {
        self.console(stream)
            .render(&Renderer::new(&self).widget(document))
    }

    /// `document` as text in the colour decided for `stream`, wrapping to
    /// width only when `stream` is attached to a terminal or an explicit width
    /// was set on these options.
    #[cfg(feature = "view")]
    pub(crate) fn render_error_for(self, stream: ctl_term::Stream, document: &Document) -> String {
        let console = self.console(stream);
        let widget = Renderer::new(&self).widget(document);
        if self.width.is_some() || console.terminal().is_attached() {
            return console.render(&widget);
        }
        let terminal = console.terminal();
        let lines = widget.render(&Context::unbounded());
        Encoder::new(terminal.color())
            .hyperlinks(Hyperlinks::from(terminal.hyperlinks()))
            .encode(&lines)
    }

    /// Write `document` to `stream` in the colour and at the width decided for
    /// it.
    ///
    /// The error keeps the kind of the failed write, so a closed pipe is still
    /// [`io::ErrorKind::BrokenPipe`]. It goes through ctl-term's
    /// conversion rather than a boxed wrapper, which would keep the wrapper's
    /// `Debug` code in every binary that prints help.
    #[cfg(feature = "help")]
    pub(crate) fn print_for(self, stream: ctl_term::Stream, document: &Document) -> io::Result<()> {
        self.console(stream)
            .print(&Renderer::new(&self).widget(document))
            .map_err(IoError::from)
    }

    /// Build the `ctl-layout` widget tree for `document` under these options.
    #[cfg(feature = "prompt-core")]
    pub(crate) fn document_widget(self, document: &Document) -> ctl_layout::Stack<'static> {
        Renderer::new(&self).widget(document)
    }
}

impl Document {
    /// Render with explicit semantic options; see [`RenderOptions`].
    ///
    /// The string is a pure function of the document and the options: no
    /// terminal is asked. The document lays out to the explicit width, else
    /// the fallback width, else its natural width.
    ///
    /// Styles are written only under [`ColorMode::Always`], as the theme gives
    /// them, at full colour depth. [`ColorMode::Auto`] has no stream to look
    /// at here and writes none. A [`View`] and help write to a stream, so they
    /// decide width and colour for it instead.
    ///
    /// The links of linked spans follow the colour: [`ColorMode::Always`]
    /// writes each as an OSC 8 hyperlink, because the string has no terminal
    /// to ask, and every other mode writes none. A [`View`] and help write
    /// them only where ctl-term's `Terminal::hyperlinks` is on.
    #[cfg_attr(feature = "view", doc = "", doc = "[`View`]: crate::View")]
    #[cfg_attr(
        not(feature = "view"),
        doc = "",
        doc = "[`View`]: crate#cargo-features"
    )]
    #[must_use]
    #[expect(
        clippy::large_types_passed_by_value,
        reason = "public signature that takes the options by value, as every RenderOptions builder does; a reference would break every caller"
    )]
    pub fn render(&self, options: RenderOptions) -> String {
        Renderer::new(&options).render(self)
    }
}

#[cfg(test)]
mod tests;
