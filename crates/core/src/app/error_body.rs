//! The [`ErrorBody`] of a parse error and of a handler error: one field per
//! part, so a caller that reads the JSON envelope never parses prose.

#[cfg(feature = "input-document")]
use anyhow::Error as AnyhowError;
use clap::error::ErrorKind;
#[cfg(feature = "error-context")]
use clap::error::{ContextKind, ContextValue};
use clap::{ArgMatches, Command};
use ctl_text::StrExt;

use crate::help;
#[cfg(any(
    feature = "input-yaml",
    feature = "input-json",
    feature = "input-jsonc",
    feature = "input-toml"
))]
use crate::input::{InputError, Problem};
#[cfg(any(
    feature = "input-yaml",
    feature = "input-json",
    feature = "input-jsonc",
    feature = "input-toml"
))]
use crate::model::InputProblem;
use crate::model::{ErrorBody, ParseFailure};

pub(in crate::app) mod command_error;
pub(crate) mod similarity;
pub(in crate::app) mod suggest;

/// The body of a parse error: clap's first line as `message`, clap's text
/// with any contextual `Usage:` line replaced by ctl-core's canonical usage
/// line as `text` for the formats that print it, the reason and, with
/// `error-context`, clap's parts as `parse`, and the usage line of the
/// command `selected` read from.
///
/// `selected` is what the lenient read of the arguments found, so the usage
/// line is the one of the subcommand the caller reached, or the root's when
/// the read found none.
pub(crate) fn parse_error(
    bin: &str,
    error: &clap::Error,
    command: &Command,
    selected: Option<&ArgMatches>,
) -> ErrorBody {
    let rendered = error.to_string();
    let usage = help::usage_line(command, selected);
    let text = replace_usage_line(parse_error_text(&rendered), &usage);
    ErrorBody::new(bin, text.lines().next().unwrap_or_default().to_owned())
        .with_text(text)
        .usage(usage)
        .parse(parse_failure(error))
}

/// Replace Clap's contextual `Usage:` block with ctl-core's canonical usage
/// line so env-populated options never appear as required arguments in pretty
/// parse errors.
fn replace_usage_line(text: &str, usage: &str) -> String {
    if usage.is_empty() || !text.lines().any(|line| line.starts_with("Usage: ")) {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len() + usage.len());
    let mut in_usage = false;
    let mut wrote_any = false;
    for line in text.lines() {
        if in_usage && line.starts_with(' ') && !line.is_blank() {
            continue;
        }
        if wrote_any {
            out.push('\n');
        }
        wrote_any = true;
        if line.starts_with("Usage: ") {
            out.push_str("Usage: ");
            out.push_str(usage);
            in_usage = true;
        } else {
            in_usage = false;
            out.push_str(line);
        }
    }
    out
}

/// Clap's rendered error without its leading `error: `, so a parse error
/// reads `bin: text` like every other error.
pub(super) fn parse_error_text(rendered: &str) -> &str {
    rendered.trim().trim_prefix("error: ")
}

/// The body of an error a handler returned: its outermost error as
/// `message` and the rest of its chain as `causes`.
///
/// `text` is the whole chain joined with `: `, as `{error:#}` prints it.
///
/// With an input feature, an [`InputError`] in the chain fills `problems`
/// and is no cause. One that is the whole error gives `message` its summary.
pub(crate) fn handler_error(bin: &str, error: &anyhow::Error) -> ErrorBody {
    let mut links = error.chain().map(ToString::to_string).collect::<Vec<_>>();
    let text = links.join(": ");
    let message = links.remove(0);
    #[cfg(any(
        feature = "input-yaml",
        feature = "input-json",
        feature = "input-jsonc",
        feature = "input-toml"
    ))]
    {
        let refused = error
            .chain()
            .filter_map(|cause| cause.downcast_ref::<InputError>())
            .collect::<Vec<_>>();
        if !refused.is_empty() {
            let message = error
                .chain()
                .next()
                .and_then(|outermost| outermost.downcast_ref::<InputError>())
                .map_or(message, summary);
            let causes = error
                .chain()
                .skip(1)
                .zip(links)
                .filter(|(cause, _)| !cause.is::<InputError>())
                .map(|(_, link)| link);
            let problems = refused.iter().flat_map(|refused| {
                refused
                    .problems
                    .iter()
                    .map(|problem| input_problem(&refused.name, problem))
            });
            return ErrorBody::new(bin, message)
                .causes(causes)
                .problems(problems)
                .with_text(text);
        }
    }
    ErrorBody::new(bin, message).causes(links).with_text(text)
}

/// The body of an input document ctl-core refused: its summary as `message`
/// and each problem in `problems`, as for any refused input, so the pretty
/// text is the `InputError`'s own display, one problem per line.
#[cfg(feature = "input-document")]
pub(crate) fn refused_document(bin: &str, refused: InputError) -> ErrorBody {
    handler_error(bin, &AnyhowError::new(refused))
}

/// The body of a clap error that `refused` places on a key of the document:
/// the one problem, and clap's parts as `parse` and the usage line of the
/// command `selected` read from, as for any parse error.
#[cfg(feature = "input-document")]
pub(crate) fn refused_input(
    bin: &str,
    refused: InputError,
    error: &clap::Error,
    command: &Command,
    selected: Option<&ArgMatches>,
) -> ErrorBody {
    refused_document(bin, refused)
        .usage(help::usage_line(command, selected))
        .parse(parse_failure(error))
}

/// What a refused input is in one sentence: its name and the number of its
/// problems, whatever the number. The problems themselves are `problems`.
#[cfg(any(
    feature = "input-yaml",
    feature = "input-json",
    feature = "input-jsonc",
    feature = "input-toml"
))]
fn summary(refused: &InputError) -> String {
    let count = refused.problems.len();
    let noun = if count == 1 { "problem" } else { "problems" };
    format!("{} has {count} {noun}", refused.name)
}

#[cfg(any(
    feature = "input-yaml",
    feature = "input-json",
    feature = "input-jsonc",
    feature = "input-toml"
))]
fn input_problem(input: &str, problem: &Problem) -> InputProblem {
    let mut placed = InputProblem::new(input, problem.message.as_str());
    if let Some(line) = problem.line {
        placed = placed.line(line);
    }
    if let Some(column) = problem.column {
        placed = placed.column(column);
    }
    if !problem.field.is_empty() {
        placed = placed.field(problem.field.as_str());
    }
    placed
}

/// The reason of a parse error, and with `error-context` the parts clap read.
fn parse_failure(error: &clap::Error) -> ParseFailure {
    let parse = ParseFailure::new(reason(error.kind()));
    #[cfg(feature = "error-context")]
    let parse = context(error, parse);
    parse
}

/// Clap's error kind in snake case. A kind a later clap adds reads as
/// `unknown`, since the set is not closed.
const fn reason(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::InvalidValue => "invalid_value",
        ErrorKind::UnknownArgument => "unknown_argument",
        ErrorKind::InvalidSubcommand => "invalid_subcommand",
        ErrorKind::NoEquals => "no_equals",
        ErrorKind::ValueValidation => "value_validation",
        ErrorKind::TooManyValues => "too_many_values",
        ErrorKind::TooFewValues => "too_few_values",
        ErrorKind::WrongNumberOfValues => "wrong_number_of_values",
        ErrorKind::ArgumentConflict => "argument_conflict",
        ErrorKind::MissingRequiredArgument => "missing_required_argument",
        ErrorKind::MissingSubcommand => "missing_subcommand",
        ErrorKind::InvalidUtf8 => "invalid_utf8",
        ErrorKind::DisplayHelp => "display_help",
        ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand => {
            "display_help_on_missing_argument_or_subcommand"
        }
        ErrorKind::DisplayVersion => "display_version",
        ErrorKind::Io => "io",
        ErrorKind::Format => "format",
        _ => "unknown",
    }
}

/// `parse` with the parts clap's error context holds, each in the field of its
/// kind. A `Usage` is left out, since ctl-core renders the usage line itself
/// for every parse error, and so is a kind a later clap adds.
#[cfg(feature = "error-context")]
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "ContextKind is non_exhaustive, and Usage has no field"
)]
fn context(error: &clap::Error, mut parse: ParseFailure) -> ParseFailure {
    let missing = error.kind() == ErrorKind::MissingRequiredArgument;
    for (kind, value) in error.context() {
        let texts = plain(value);
        let one = || (!texts.is_empty()).then(|| texts.join(", "));
        match kind {
            ContextKind::InvalidArg if missing => parse.missing = texts,
            ContextKind::InvalidArg => parse.argument = one(),
            ContextKind::InvalidValue => parse.rejected = one(),
            ContextKind::InvalidSubcommand => parse.subcommand = one(),
            ContextKind::TrailingArg => parse.trailing_argument = one(),
            ContextKind::ValidValue => parse.allowed = texts,
            ContextKind::ValidSubcommand => parse.valid_subcommands = texts,
            ContextKind::SuggestedArg => parse.suggested_arguments = texts,
            ContextKind::SuggestedValue => parse.suggested_inputs = texts,
            ContextKind::SuggestedSubcommand => parse.suggested_subcommands = texts,
            ContextKind::SuggestedCommand => parse.suggested_commands = texts,
            ContextKind::PriorArg => parse.conflicts_with = texts,
            ContextKind::Suggested => parse.tips = texts,
            ContextKind::Custom => parse.notes = texts,
            ContextKind::ActualNumValues => parse.received_count = count(value),
            ContextKind::ExpectedNumValues => parse.expected_count = count(value),
            ContextKind::MinValues => parse.min_count = count(value),
            _ => {}
        }
    }
    parse
}

/// The number of a context value.
#[cfg(feature = "error-context")]
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "ContextValue is non_exhaustive, and only Number is a count"
)]
fn count(value: &ContextValue) -> Option<usize> {
    match value {
        ContextValue::Number(number) => usize::try_from(*number).ok(),
        _ => None,
    }
}

/// The strings of one context value, with no styling.
#[cfg(feature = "error-context")]
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "ContextValue is non_exhaustive, and a value a later clap adds reads as its text"
)]
fn plain(value: &ContextValue) -> Vec<String> {
    match value {
        ContextValue::None => Vec::new(),
        ContextValue::String(text) => vec![text.clone()],
        ContextValue::Strings(texts) => texts.clone(),
        ContextValue::StyledStr(text) => vec![text.to_string()],
        ContextValue::StyledStrs(texts) => texts.iter().map(ToString::to_string).collect(),
        other => vec![other.to_string()],
    }
}

#[cfg(test)]
mod tests;
