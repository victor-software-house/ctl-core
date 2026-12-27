//! Environment variable parsing and validation for
//! [`RenderOptions`](super::RenderOptions).

use std::env;
use std::num::NonZeroU16;

use ctl_layout::{Frame, RecordStyle, RowSeparation, WidthBalance};

use crate::document::{CellLineLimit, TableFit};

/// A style a user can name in an environment variable.
pub(crate) trait EnvChoice: Copy + 'static {
    /// Accepted canonical names, in the order a warning lists them.
    #[cfg(feature = "app")]
    const NAMES: &'static [&'static str];

    /// Parse a raw environment value, ignoring surrounding ASCII whitespace.
    fn parse(raw: &str) -> Option<Self>;
}

macro_rules! impl_env_choice {
    ($($ty:ty),+ $(,)?) => {
        $(
            impl EnvChoice for $ty {
                #[cfg(feature = "app")]
                const NAMES: &'static [&'static str] = Self::NAMES;

                fn parse(raw: &str) -> Option<Self> {
                    Self::parse_str(raw)
                }
            }
        )+
    };
}

impl_env_choice!(RecordStyle, Frame, TableFit, WidthBalance, RowSeparation);

/// The first value among the variables in `names` that `accepts`. Every
/// kind of setting reads its variable through it.
fn env_accepted(
    names: &[&str],
    value: &dyn Fn(&str) -> Option<String>,
    accepts: &dyn Fn(&str) -> bool,
) -> Option<String> {
    names
        .iter()
        .filter_map(|name| value(name))
        .find(|raw| accepts(raw))
}

/// One line per variable in `names` whose value `accepts` refuses, with
/// `hint` saying what is accepted. Every kind of setting warns through it.
#[cfg(feature = "app")]
fn env_refused(
    names: &[&str],
    value: &dyn Fn(&str) -> Option<String>,
    accepts: &dyn Fn(&str) -> bool,
    hint: &dyn Fn() -> String,
) -> Vec<String> {
    names
        .iter()
        .filter_map(|name| {
            let raw = value(name)?;
            (!accepts(&raw)).then(|| format!("{name}={raw} is ignored; use {}", hint()))
        })
        .collect()
}

/// The first variable in `names` that holds an accepted value.
pub(crate) fn env_choice<T: EnvChoice>(
    names: &[&str],
    value: impl Fn(&str) -> Option<String>,
) -> Option<T> {
    env_accepted(names, &value, &|raw| T::parse(raw).is_some()).and_then(|raw| T::parse(&raw))
}

/// One line per variable in `names` whose value is not accepted.
#[cfg(feature = "app")]
pub(crate) fn env_choice_warnings<T: EnvChoice>(
    names: &[&str],
    value: impl Fn(&str) -> Option<String>,
) -> Vec<String> {
    env_refused(names, &value, &|raw| T::parse(raw).is_some(), &|| {
        format!("one of {}", T::NAMES.join(", "))
    })
}

fn parse_cells(raw: &str) -> Option<u16> {
    raw.trim().parse().ok()
}

/// The first variable in `names` that holds a whole number of cells.
pub(super) fn env_cells(names: &[&str], value: &dyn Fn(&str) -> Option<String>) -> Option<u16> {
    env_accepted(names, value, &|raw| parse_cells(raw).is_some())
        .as_deref()
        .and_then(parse_cells)
}

/// One line per variable in `names` whose value is not a whole number of
/// cells.
#[cfg(feature = "app")]
pub(super) fn env_cells_warnings(
    names: &[&str],
    value: &dyn Fn(&str) -> Option<String>,
) -> Vec<String> {
    env_refused(names, value, &|raw| parse_cells(raw).is_some(), &|| {
        "a whole number of cells".to_owned()
    })
}

/// Parse a whole number of lines: `0` disables the cap
/// ([`CellLineLimit::Unlimited`]), positive integers cap wrapped body cells at
/// that many lines.
fn parse_max_cell_lines(raw: &str) -> Option<CellLineLimit> {
    parse_cells(raw).map(|lines| CellLineLimit::from_option(NonZeroU16::new(lines)))
}

/// The first variable in `names` that holds a whole number of lines.
pub(super) fn env_max_cell_lines(
    names: &[&str],
    value: &dyn Fn(&str) -> Option<String>,
) -> Option<CellLineLimit> {
    env_accepted(names, value, &|raw| parse_max_cell_lines(raw).is_some())
        .as_deref()
        .and_then(parse_max_cell_lines)
}

/// One line per variable in `names` whose value is not a whole number of
/// lines.
#[cfg(feature = "app")]
pub(super) fn env_max_cell_lines_warnings(
    names: &[&str],
    value: &dyn Fn(&str) -> Option<String>,
) -> Vec<String> {
    env_refused(
        names,
        value,
        &|raw| parse_max_cell_lines(raw).is_some(),
        &|| "a whole number of lines".to_owned(),
    )
}

fn parse_column_shares(raw: &str) -> Option<Vec<NonZeroU16>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    trimmed
        .split(',')
        .map(|part| parse_cells(part).and_then(NonZeroU16::new))
        .collect()
}

/// The first variable in `names` that holds comma-separated positive integers.
pub(super) fn env_column_shares(
    names: &[&str],
    value: &dyn Fn(&str) -> Option<String>,
) -> Option<Vec<NonZeroU16>> {
    env_accepted(names, value, &|raw| parse_column_shares(raw).is_some())
        .as_deref()
        .and_then(parse_column_shares)
}

/// One line per variable in `names` whose value is not comma-separated
/// positive integers.
#[cfg(feature = "app")]
pub(super) fn env_column_shares_warnings(
    names: &[&str],
    value: &dyn Fn(&str) -> Option<String>,
) -> Vec<String> {
    env_refused(
        names,
        value,
        &|raw| parse_column_shares(raw).is_some(),
        &|| "comma-separated positive integers".to_owned(),
    )
}

/// A set, non-empty environment variable.
pub(crate) fn process_env(name: &str) -> Option<String> {
    env::var(name).ok().filter(|value| !value.is_empty())
}
