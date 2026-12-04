//! Shared argument filtering for input documents and input schemas.

use clap::{Arg, ArgAction, Command};

/// The arguments ctl-core's own flags declare, which the output view reads
/// from the command line before any document is read.
const OUTPUT_IDS: [&str; 5] = ["format", "json", "stream", "color", "no_color"];

/// The id of `--input`.
const INPUT_ID: &str = "input";
/// The id of `--input-format`.
const INPUT_FORMAT_ID: &str = "input_format";

/// The arguments a document key may name.
/// Hidden arguments, help, version, `--input`, `--input-format`, registered
/// format shorthands, and the format/color/stream output flags (`format`,
/// `json`, `stream`, `color`, `no_color`) are excluded because the view reads
/// them before any document is read; `-q`/`--quiet` remains accepted as a
/// document key.
pub(in crate::app) fn usable(arg: &Arg, reserved: &[&str]) -> bool {
    let id = arg.get_id().as_str();
    !arg.is_hide_set()
        && !matches!(
            arg.get_action(),
            ArgAction::Help | ArgAction::HelpShort | ArgAction::HelpLong | ArgAction::Version
        )
        && id != INPUT_ID
        && id != INPUT_FORMAT_ID
        && !OUTPUT_IDS.contains(&id)
        && !reserved.contains(&id)
}

/// The argument a key names at `level`: a long name, else a positional's id.
pub(in crate::app) fn named<'a>(
    level: &'a Command,
    key: &str,
    reserved: &[&str],
) -> Option<&'a Arg> {
    level
        .get_arguments()
        .filter(|arg| usable(arg, reserved))
        .find(|arg| arg.get_long() == Some(key))
        .or_else(|| {
            level
                .get_positionals()
                .filter(|arg| usable(arg, reserved))
                .find(|arg| arg.get_id() == key)
        })
}
