//! Where the tokens of a document go in the command line.

use std::ffi::OsString;

use clap::Command;

use crate::flags::levels;

/// The subcommand the command line selects, and where the document's option
/// tokens go in it.
/// That is right after the name of the subcommand, or right after the binary
/// name at the root.
#[derive(Debug, Eq, PartialEq)]
pub(super) struct Selected {
    /// The names of the selected subcommands, outermost first, as the command
    /// declares them. An alias or an inferred prefix reads as its name.
    pub(super) path: Vec<String>,
    /// The index of the first token the document's tokens come before.
    pub(super) at: usize,
}

/// The subcommand path that Clap selects from `raw`.
/// The read is lenient, so a missing value or a required argument that is not
/// there yet does not end it.
///
/// `None` when Clap stops for help or version.
fn path(command: &Command, raw: &[OsString]) -> Option<Vec<String>> {
    let mut probe = command.clone().ignore_errors(true);
    let matches = probe.try_get_matches_from_mut(raw).ok()?;
    Some(
        levels(&probe, &matches, command)
            .iter()
            .skip(1)
            .map(|(level, _)| level.get_name().to_owned())
            .collect(),
    )
}

/// Find the selected subcommand and where its name ends, by probing growing
/// prefixes of `raw` with Clap itself.
///
/// The first prefix whose lenient read selects the whole path ends at the last
/// name.
/// Clap alone knows whether a token is a subcommand name, an inferred prefix
/// of one, a flag that selects one, or the value of an option.
/// So no other reading of the command line is written here.
///
/// `None` when Clap stops for help or version, or no prefix selects the path.
pub(super) fn selected(command: &Command, raw: &[OsString]) -> Option<Selected> {
    let path = path(command, raw)?;
    let at = (1..=raw.len()).find(|end| {
        raw.get(..*end)
            .and_then(|prefix| self::path(command, prefix))
            .is_some_and(|found| found == path)
    })?;
    Some(Selected { path, at })
}

#[cfg(test)]
mod tests;
