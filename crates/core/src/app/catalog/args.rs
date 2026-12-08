//! Clap argument metadata and short-option audit helpers for
//! [`CommandCatalog`](super::CommandCatalog).

use std::collections::BTreeSet;

use clap::Arg;
use serde::Serialize;

/// One positional argument or flag declared on a command in a
/// [`CommandCatalog`](super::CommandCatalog).
///
/// A field can join this struct in a minor release.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[non_exhaustive]
pub struct CommandArgument {
    /// Clap argument identifier.
    pub id: String,
    /// Positional index, absent for options and flags.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index: Option<usize>,
    /// Short flag name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short: Option<char>,
    /// Long flag name without leading dashes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub long: Option<String>,
    /// Visible short aliases.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub visible_short_aliases: Vec<char>,
    /// All short aliases, including hidden aliases.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub short_aliases: Vec<char>,
    /// Visible long aliases.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub visible_aliases: Vec<String>,
    /// All long aliases, including hidden aliases.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    /// Value names shown by Clap.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub value_names: Vec<String>,
    /// Short argument description.
    pub help: String,
    /// Detailed argument description, when distinct from `help`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub long_help: Option<String>,
    /// Environment variable bound to this argument, when declared.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub env: Option<String>,
    /// Default values shown by Clap. Serializes as `default_values`.
    #[serde(rename = "default_values", skip_serializing_if = "Vec::is_empty")]
    pub defaults: Vec<String>,
    /// Visible enumerated choices accepted by the argument. Serializes as
    /// `possible_values`.
    #[serde(rename = "possible_values", skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
    /// Whether Clap requires the argument.
    pub requirement: ArgumentRequirement,
    /// Whether Clap propagates the argument to subcommands.
    pub scope: ArgumentScope,
    /// Whether Clap hides the argument.
    pub hidden: bool,
    /// Whether the argument action accepts values. Serializes as
    /// `takes_values`.
    #[serde(rename = "takes_values")]
    pub accepts_input: bool,
}

/// Whether Clap requires an argument, as [`CommandArgument::requirement`]
/// reports.
///
/// The set is closed because Clap marks an argument required or leaves it
/// optional.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ArgumentRequirement {
    /// The invocation can omit this argument.
    Optional,
    /// The invocation must provide this argument.
    Required,
}

/// How far Clap propagates an argument, as [`CommandArgument::scope`] reports.
///
/// The set is closed because Clap marks an argument global or keeps it local
/// to its declaring command.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ArgumentScope {
    /// The argument belongs only to its declaring command.
    Local,
    /// The argument remains available to nested subcommands.
    Global,
}

/// Build a [`CommandArgument`] from a Clap [`Arg`].
pub(super) fn from_clap(argument: &Arg) -> CommandArgument {
    let help = argument.get_help().map_or_default(ToString::to_string);
    let long_help = argument
        .get_long_help()
        .map(ToString::to_string)
        .filter(|long| long != &help && !long.is_empty());
    let env = argument
        .get_env()
        .and_then(|value| value.to_str())
        .map(ToOwned::to_owned);
    let defaults = argument
        .get_default_values()
        .iter()
        .filter_map(|value| value.to_str().map(ToOwned::to_owned))
        .collect();
    let choices = argument
        .get_possible_values()
        .into_iter()
        .filter(|value| !value.is_hide_set())
        .map(|value| value.get_name().to_owned())
        .collect();

    CommandArgument {
        id: argument.get_id().to_string(),
        index: argument.get_index(),
        short: argument.get_short(),
        long: argument.get_long().map(ToOwned::to_owned),
        visible_short_aliases: argument.get_visible_short_aliases().unwrap_or_default(),
        short_aliases: argument.get_all_short_aliases().unwrap_or_default(),
        visible_aliases: argument
            .get_visible_aliases()
            .unwrap_or_default()
            .iter()
            .map(|alias| (*alias).to_owned())
            .collect(),
        aliases: argument
            .get_all_aliases()
            .unwrap_or_default()
            .iter()
            .map(|alias| (*alias).to_owned())
            .collect(),
        value_names: argument
            .get_value_names()
            .unwrap_or_default()
            .iter()
            .map(ToString::to_string)
            .collect(),
        help,
        long_help,
        env,
        defaults,
        choices,
        requirement: if argument.is_required_set() {
            ArgumentRequirement::Required
        } else {
            ArgumentRequirement::Optional
        },
        scope: if argument.is_global_set() {
            ArgumentScope::Global
        } else {
            ArgumentScope::Local
        },
        hidden: argument.is_hide_set(),
        accepts_input: argument.get_action().takes_values(),
    }
}

/// Record any long option in `arguments` that lacks both a short flag and a
/// visible short alias.
pub(super) fn collect_missing_shorts(
    path: &str,
    arguments: &[CommandArgument],
    missing: &mut Vec<(String, String)>,
) {
    for argument in arguments {
        if let Some(long) = &argument.long
            && argument.short.is_none()
            && argument.visible_short_aliases.is_empty()
        {
            missing.push((path.to_owned(), long.clone()));
        }
    }
}

/// Validate `missing` long-only options against an `allow` list of scoped flag
/// tokens (`--format` or `status --archived`).
pub(super) fn check_require_shorts<'a>(
    missing: Vec<(String, String)>,
    allow: impl IntoIterator<Item = &'a str>,
) -> Result<(), String> {
    let allowed: BTreeSet<&str> = allow.into_iter().collect();
    let remaining: Vec<(String, String)> = missing
        .into_iter()
        .filter(|(path, long)| !allowed.contains(scoped_long(path, long).as_str()))
        .collect();
    if remaining.is_empty() {
        return Ok(());
    }
    let listing = remaining
        .iter()
        .map(|(path, long)| scoped_long(path, long))
        .collect::<Vec<_>>()
        .join(", ");
    Err(format!("long option has no short: {listing}"))
}

fn scoped_long(path: &str, long: &str) -> String {
    if path.is_empty() { format!("--{long}") } else { format!("{path} --{long}") }
}
