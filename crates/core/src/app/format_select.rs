//! Format selection and exit-code helpers for [`super::App`].

use std::ffi::OsString;
use std::process::ExitCode;

use clap::error::ErrorKind;
use clap::parser::ValueSource;
use clap::{ArgMatches, Command, Error as ClapError};

use crate::format::{FormatName, Formats, unknown_format};

/// The format the command line, or else the variables, name, among `--format`,
/// `--json`, and the shorthand of every registered format.
///
/// A value from the command line outranks one from a variable. Two flags, or
/// two variables, that name different formats are a usage error that names
/// both, because neither can be told to win. The derived flag structs
/// reconcile `--format` with `--json` the same way for a CLI without `App`,
/// but only `App` knows the shorthands and variables of a custom registry.
///
/// `--json` names `json` whatever the registry holds, so a CLI that replaces
/// `json` with a format that has no shorthand still selects it with `--json`.
///
/// # Errors
///
/// An `ArgumentConflict` error for two flags or two variables that name
/// different formats, and an `InvalidValue` error, exit code 2, for a name
/// the registry lacks, such as `--json` once `json` is removed. It names the
/// value, the variable it came from, and the registered names.
pub(super) fn requested_format(
    command: &Command,
    matches: &ArgMatches,
    formats: &Formats,
) -> Result<Option<FormatName>, clap::Error> {
    struct Given {
        flag: String,
        env: String,
        name: FormatName,
        from_line: bool,
    }
    let env_of = |id: &str| {
        command
            .get_arguments()
            .find(|arg| arg.get_id() == id)
            .and_then(|arg| arg.get_env())
            .map_or_else(|| id.to_owned(), |name| name.to_string_lossy().into_owned())
    };
    let from = |id: &str| match matches.value_source(id) {
        Some(ValueSource::CommandLine) => Some(true),
        Some(ValueSource::EnvVariable) => Some(false),
        _ => None,
    };
    let mut given = Vec::new();
    if let Ok(Some(name)) = matches.try_get_one::<FormatName>("format")
        && let Some(from_line) = from("format")
    {
        given.push(Given {
            flag: format!("--format {name}"),
            env: env_of("format"),
            name: *name,
            from_line,
        });
    }
    for (long, name) in formats.shorthands() {
        if matches!(matches.try_get_one::<bool>(long), Ok(Some(true)))
            && let Some(from_line) = from(long)
        {
            given.push(Given {
                flag: format!("--{long}"),
                env: env_of(long),
                name,
                from_line,
            });
        }
    }
    for from_line in [true, false] {
        let mut set = given.iter().filter(|given| given.from_line == from_line);
        let Some(first) = set.next() else {
            continue;
        };
        if let Some(other) = set.find(|other| other.name != first.name) {
            let message = if from_line {
                format!(
                    "the arguments `{}` and `{}` name different formats\n",
                    first.flag, other.flag
                )
            } else {
                format!(
                    "the variables `{}` and `{}` name different formats\n",
                    first.env, other.env
                )
            };
            return Err(
                ClapError::raw(ErrorKind::ArgumentConflict, message).format(&mut command.clone())
            );
        }
        if formats.get(first.name).is_none() {
            let variable = (!from_line).then_some(first.env.as_str());
            return Err(
                unknown_format(first.name.as_str(), variable, &mut formats.names())
                    .format(&mut command.clone()),
            );
        }
        return Ok(Some(first.name));
    }
    Ok(None)
}

pub(super) fn is_clap_display(kind: ErrorKind) -> bool {
    matches!(
        kind,
        ErrorKind::DisplayVersion
            | ErrorKind::DisplayHelp
            | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand
    )
}

pub(super) fn exit_code(code: i32) -> ExitCode {
    u8::try_from(code).map_or(ExitCode::FAILURE, ExitCode::from)
}

/// Lexically scan `raw` (stopping at `--`) for `--stream`, a registered format
/// shorthand, or `--format <name>` / `--format=<name>` so parse errors before
/// those flags still honor the requested format.
pub(super) fn scan_parse_error_format(
    formats: &Formats,
    raw: &[OsString],
) -> (Option<FormatName>, bool) {
    let mut args = raw.iter().skip(1).map(|arg| arg.to_str());
    let mut last = None;
    let mut saw_stream = false;
    while let Some(arg) = args.next() {
        let Some(arg) = arg else { continue };
        if arg == "--" {
            break;
        }
        saw_stream |= arg == "--stream";
        let shorthand = arg.strip_prefix("--").and_then(|long| {
            formats
                .shorthands()
                .find_map(|(flag, name)| (flag == long).then_some(name))
        });
        if shorthand.is_some() {
            last = shorthand;
            break;
        }
        let value = if arg == "--format" {
            args.next().flatten()
        } else {
            arg.strip_prefix("--format=")
        };
        let named = value.and_then(|value| formats.names().find(|name| name.as_str() == value));
        if named.is_some() {
            last = named;
        }
    }
    (last, saw_stream)
}
