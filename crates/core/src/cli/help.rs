//! Styled help extracted from Clap and rendered as a semantic document.
//!
//! [`App`] prints help for you. These functions serve a CLI that
//! drives its own lifecycle. [`document`] turns a Clap command into a
//! [`Document`], and the `try_emit` functions print it when the arguments
//! ask for help. Help uses the same renderer, theme, and width policy as
//! command output.
//!
//! ```
//! use clap::Parser;
//! use ctl_core::help::document;
//!
//! #[derive(Parser)]
//! #[command(name = "toy", about = "A toy")]
//! struct Cli {}
//!
//! let help = document(<Cli as clap::CommandFactory>::command());
//! assert!(!help.is_empty());
//! ```
#![cfg_attr(feature = "app", doc = "", doc = "[`App`]: crate::App")]
#![cfg_attr(not(feature = "app"), doc = "", doc = "[`App`]: crate#cargo-features")]

use std::ffi::OsString;
use std::{env, io};

#[cfg(feature = "app")]
use clap::ArgMatches;
use clap::{Command, CommandFactory};
use ctl_term::Stream;

use crate::document::{Column, Document, Role, Section, Table, Text};
use crate::parser;
use crate::render::RenderOptions;

mod agent;

pub use agent::{AgentHelp, AgentHelpPlacement};

/// Whether `--help` projects structured examples from `SkillDoc` and
/// `CommandMeta` when Clap declares no explicit `after_help` or
/// `after_long_help`.
///
/// Closed set: structured examples either render on `--help` (`LongOnly`) or
/// are disabled (`Disabled`). Brief `-h` help always stays compact.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum HelpExamples {
    /// Project structured examples onto `--help` and `help <command>` while
    /// keeping `-h` brief (the default).
    #[default]
    LongOnly,
    /// Do not auto-project structured examples onto `--help`.
    Disabled,
}

/// Callback resolving projected `Examples` sections for a selected command
/// path.
pub(crate) type ExamplesLookup<'a> = &'a dyn Fn(&[String]) -> Option<Section>;

/// Optional root command groups, per-path examples lookup, and agent footer
/// passed from [`App`](crate::App) into help rendering.
pub(crate) struct HelpExtras<'a> {
    pub(crate) groups: &'a [CommandGroup],
    pub(crate) examples: Option<ExamplesLookup<'a>>,
    pub(crate) agent_help: Option<&'a AgentHelp>,
}

impl HelpExtras<'_> {
    pub(crate) const fn empty() -> Self {
        Self {
            groups: &[],
            examples: None,
            agent_help: None,
        }
    }
}

const NARROW_HELP_WIDTH: u16 = 64;

/// Print styled help to stdout when the process argv asks for it, and return
/// `true`. Return `false` and print nothing otherwise.
///
/// Colour comes from the `--color` and `--no-color` flags in argv. Use
/// [`try_emit_with_options`] to control the width and style policy.
///
/// # Errors
///
/// Returns the error from writing help to stdout.
///
/// # Panics
///
/// Panics when the command disables `-h/--help` or `-V/--version`.
pub fn try_emit<C: CommandFactory>() -> io::Result<bool> {
    let raw = env::args_os().collect::<Vec<_>>();
    let color = parser::parsed_output(C::command(), &raw).color;
    try_emit_with_options::<C>(RenderOptions::new(color))
}

/// Like [`try_emit`], rendering with `options` in place of the defaults.
///
/// # Errors
///
/// Returns the error from writing help to stdout.
///
/// # Panics
///
/// Panics when the command disables `-h/--help` or `-V/--version`.
#[expect(
    clippy::large_types_passed_by_value,
    reason = "public signature that takes the options by value, as every RenderOptions builder does; a reference would break every caller"
)]
pub fn try_emit_with_options<C: CommandFactory>(options: RenderOptions) -> io::Result<bool> {
    let args = env::args_os()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    try_emit_from_with_options::<C>(&args, options)
}

/// Like [`try_emit`], reading `args` in place of the process argv. The first
/// item is the binary name.
///
/// # Errors
///
/// Returns the error from writing help to stdout.
///
/// # Panics
///
/// Panics when the command disables `-h/--help` or `-V/--version`.
pub fn try_emit_from<C: CommandFactory>(args: &[String]) -> io::Result<bool> {
    let raw = args.iter().map(OsString::from).collect::<Vec<_>>();
    let color = parser::parsed_output(C::command(), &raw).color;
    try_emit_from_with_options::<C>(args, RenderOptions::new(color))
}

/// Like [`try_emit`], reading `args` and rendering with `options`.
///
/// # Errors
///
/// Returns the error from writing help to stdout.
///
/// # Panics
///
/// Panics when the command disables `-h/--help` or `-V/--version`.
#[expect(
    clippy::large_types_passed_by_value,
    reason = "public signature that takes the options by value, as every RenderOptions builder does; a reference would break every caller"
)]
pub fn try_emit_from_with_options<C: CommandFactory>(
    args: &[String],
    options: RenderOptions,
) -> io::Result<bool> {
    try_emit_grouped(&C::command(), args, &options, &HelpExtras::empty())
}

/// Print the root command's help to stderr, as shown for a bare invocation of
/// a command that requires input.
///
/// Colour and width are decided for stderr, not stdout. Help printed after a
/// usage error then fits the terminal stderr writes to, even when stdout is a
/// pipe.
///
/// # Errors
///
/// Returns the error from writing help to stderr.
#[expect(
    clippy::large_types_passed_by_value,
    reason = "public signature that takes the options by value, as every RenderOptions builder does; a reference would break every caller"
)]
pub fn emit_bare_with_options<C: CommandFactory>(options: RenderOptions) -> io::Result<()> {
    emit_bare_grouped(C::command(), &options, &HelpExtras::empty())
}

/// [`emit_bare_with_options`] for `command`, with the root's commands under
/// `extras.groups` and optional `extras.agent_help`. `App` passes the command
/// it augmented with the CLI's formats.
pub(crate) fn emit_bare_grouped(
    command: Command,
    options: &RenderOptions,
    extras: &HelpExtras<'_>,
) -> io::Result<()> {
    options.print_for(
        Stream::Stderr,
        &render(
            command,
            Detail::Short,
            extras.groups,
            None,
            extras.agent_help,
        ),
    )
}

/// [`try_emit_from_with_options`] for `command`, with the root's commands
/// under `extras.groups`, optional structured examples, and optional
/// `extras.agent_help`.
pub(crate) fn try_emit_grouped(
    command: &Command,
    args: &[String],
    options: &RenderOptions,
    extras: &HelpExtras<'_>,
) -> io::Result<bool> {
    let raw = args.iter().map(OsString::from).collect::<Vec<_>>();
    if !parser::wants_help(command, &raw) {
        return Ok(false);
    }
    emit_selected(command, args, options, extras)?;
    Ok(true)
}

/// Help for the command `args` select, to stdout, as a help request prints it:
/// the summary for `-h`, and the long form for `--help` and the `help`
/// subcommand.
pub(crate) fn emit_selected(
    declared: &Command,
    args: &[String],
    options: &RenderOptions,
    extras: &HelpExtras<'_>,
) -> io::Result<()> {
    let (command, path) = help_command(declared, args);
    let is_root = path.is_empty();
    let groups = if is_root { extras.groups } else { &[] };
    let footer = if is_root { extras.agent_help } else { None };
    let level = detail(declared, args);
    let extra_examples = (level == Detail::Long)
        .then(|| extras.examples.and_then(|lookup| lookup(&path)))
        .flatten();
    options.print_for(
        Stream::Stdout,
        &render(command, level, groups, extra_examples, footer),
    )
}

/// The summary help for the command `args` select, to stderr. Clap asks for
/// it when a command that requires an argument or a subcommand gets neither,
/// or when agent mode appends targeted help after a usage error.
#[cfg(feature = "app")]
pub(crate) fn emit_selected_to_stderr(
    declared: &Command,
    args: &[String],
    options: &RenderOptions,
    extras: &HelpExtras<'_>,
) -> io::Result<()> {
    let (command, path) = help_command(declared, args);
    let is_root = path.is_empty();
    let groups = if is_root { extras.groups } else { &[] };
    let footer = if is_root { extras.agent_help } else { None };
    options.print_for(
        Stream::Stderr,
        &render(command, Detail::Short, groups, None, footer),
    )
}

/// The usage line of the command `selected` reached, without its `Usage:`
/// label and with no styling, as the usage line of the help shows it.
/// `selected` is a lenient read of the arguments: its subcommand path picks the
/// command, and the root's usage line comes back when it names none.
#[cfg(feature = "app")]
pub(crate) fn usage_line(declared: &Command, selected: Option<&ArgMatches>) -> String {
    let mut root = parser::with_help(declared.clone());
    root.build();
    let mut command = &root;
    let mut matches = selected;
    while let Some((name, below)) = matches.and_then(ArgMatches::subcommand) {
        let Some(next) = command.find_subcommand(name) else {
            break;
        };
        command = next;
        matches = Some(below);
    }
    let usage = command.clone().render_usage().to_string();
    usage.trim().trim_prefix("Usage: ").to_owned()
}

/// A heading over some of the root's commands in help, in the order the
/// heading names them. `App::command_group` builds one.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CommandGroup {
    pub(crate) heading: String,
    pub(crate) commands: Vec<String>,
}

/// How much help a request asks for, as Clap tells `-h` from `--help`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Detail {
    /// `-h`, a bare invocation, and a missing argument: `about`, each
    /// argument's `help`, and `after_help`.
    Short,
    /// `--help` and the `help` subcommand: `long_about`, each argument's
    /// `long_help`, and `after_long_help`, each falling back to its short
    /// form.
    Long,
}

/// The detail a help request in `args` asks for, as Clap reads the flag
/// that stopped it: the long form for `--help` and the `help` subcommand,
/// and the summary for `-h`.
fn detail(declared: &Command, args: &[String]) -> Detail {
    let raw = args.iter().map(OsString::from).collect::<Vec<_>>();
    if parser::wants_long_help(declared, &raw) {
        Detail::Long
    } else {
        Detail::Short
    }
}

/// The command `args` select, and its subcommand path segments (empty for the
/// root command).
fn help_command(declared: &Command, args: &[String]) -> (Command, Vec<String>) {
    let mut root = parser::with_help(declared.clone());
    root.build();
    select_command(root, declared.clone(), args.get(1..).unwrap_or(&[]))
}

fn select_command(
    mut command: Command,
    mut declared: Command,
    args: &[String],
) -> (Command, Vec<String>) {
    let mut path = Vec::new();
    for value in args {
        if value == "-h" || value == "--help" {
            break;
        }
        if value.starts_with('-') {
            continue;
        }
        let declared_next = declared
            .get_subcommands()
            .find(|subcommand| subcommand.get_name() == value)
            .cloned();
        if value == "help" && declared_next.is_none() {
            continue;
        }
        let Some(next) = command
            .get_subcommands()
            .find(|subcommand| subcommand.get_name() == value)
            .cloned()
        else {
            continue;
        };
        path.push(next.get_name().to_owned());
        command = next;
        if let Some(next) = declared_next {
            declared = next;
        }
    }
    (command, path)
}

/// Build the help document of a Clap command, as `-h` shows it.
///
/// The document holds the usage line, the about text, a `Commands` section,
/// an `Arguments` section, one section per option help heading (`Options`
/// when an option names none), and an `Examples` section from the command's
/// `after_help`. Each command shows its visible aliases beside its name.
/// `--help` shows `long_about`, each argument's `long_help`, and
/// `after_long_help` in their place when the command sets them.
///
/// ctl-core's `-h/--help` flag and `help` subcommand are added, and the
/// command is built first, so derived values such as the version flag are
/// present. Hidden subcommands, arguments, and options are left out.
///
/// # Panics
///
/// In a debug build, panics when Clap's `debug_assert` finds an invalid
/// command definition, as [`parser::verify`] does.
#[must_use]
pub fn document(command: Command) -> Document {
    render(command, Detail::Short, &[], None, None)
}

/// The help document at `detail`, with the commands under `groups` first,
/// optional projected `extra_examples` when Clap declares no `after_help`, and
/// an optional dedicated `agent_help` footer after `Examples`.
fn render(
    command: Command,
    detail: Detail,
    groups: &[CommandGroup],
    extra_examples: Option<Section>,
    agent_help: Option<&AgentHelp>,
) -> Document {
    let mut command = parser::with_help(command);
    command.build();
    let usage = command.render_usage().to_string();
    let mut output =
        Document::new().paragraph(Text::new().span(Role::Heading, usage.trim().to_owned()));
    let about = match detail {
        Detail::Short => command.get_about(),
        Detail::Long => command.get_long_about().or_else(|| command.get_about()),
    };
    if let Some(about) = about {
        output = output.paragraph(about.to_string());
    }
    output = command_sections(output, &command, groups);
    output = argument_sections(output, &command, detail);
    let examples = match detail {
        Detail::Short => command.get_after_help(),
        Detail::Long => command
            .get_after_long_help()
            .or_else(|| command.get_after_help()),
    };
    if let Some(examples) = examples {
        let text = examples.to_string();
        output = output.section(Section::new(
            "Examples",
            Document::new().verbatim(text.trim_start_matches('\n')),
        ));
    } else if detail == Detail::Long
        && let Some(section) = extra_examples
    {
        output = output.section(section);
    }
    if let Some(footer) = agent_help
        && footer.should_render(detail)
        && let Some(section) = footer.to_section()
    {
        output = output.section(section);
    }
    output
}

/// One section per group, in the order the groups come, then `Commands` for
/// the visible commands no group names. A name that matches no visible
/// command is skipped, so a hidden command stays hidden.
fn command_sections(mut output: Document, command: &Command, groups: &[CommandGroup]) -> Document {
    let visible = command
        .get_subcommands()
        .filter(|subcommand| !subcommand.is_hide_set())
        .collect::<Vec<_>>();
    for group in groups {
        let members = group.commands.iter().filter_map(|name| {
            visible
                .iter()
                .copied()
                .find(|subcommand| subcommand.get_name() == name)
        });
        output = commands_section(output, group.heading.clone(), members);
    }
    let rest = visible.iter().copied().filter(|subcommand| {
        !groups.iter().any(|group| {
            group
                .commands
                .iter()
                .any(|name| name == subcommand.get_name())
        })
    });
    commands_section(output, "Commands".to_owned(), rest)
}

/// `output` with a section of `commands` under `heading`, or unchanged when
/// there are none.
fn commands_section<'a>(
    output: Document,
    heading: String,
    commands: impl Iterator<Item = &'a Command>,
) -> Document {
    let table = commands.fold(
        Table::headless([Column::untitled().role(Role::Code), Column::untitled()]),
        |table, subcommand| {
            table.row((
                command_name(subcommand),
                subcommand
                    .get_about()
                    .map_or_else(String::new, ToString::to_string),
            ))
        },
    );
    if table.is_empty() {
        return output;
    }
    output.section(Section::new(
        heading,
        Document::new().table(table.stacked_below(NARROW_HELP_WIDTH, 1)),
    ))
}

/// The command's name, then its visible aliases: `ls, list`.
fn command_name(command: &Command) -> String {
    let mut name = command.get_name().to_owned();
    for alias in command.get_visible_aliases() {
        name.push_str(", ");
        name.push_str(alias);
    }
    name
}

/// The `Arguments` section, then one section per option help heading, with
/// `Help` last.
fn argument_sections(mut output: Document, command: &Command, detail: Detail) -> Document {
    let positionals = command
        .get_positionals()
        .filter(|arg| !arg.is_hide_set())
        .fold(
            Table::headless([
                Column::untitled(),
                Column::untitled(),
                Column::untitled(),
                Column::untitled(),
            ]),
            |table, arg| {
                table.row((
                    Text::new(),
                    Text::new().metavar(value_label(arg)),
                    Text::new(),
                    description(arg, detail),
                ))
            },
        );
    if !positionals.is_empty() {
        output = output.section(Section::new(
            "Arguments",
            Document::new().table(positionals.stacked_below(NARROW_HELP_WIDTH, 3)),
        ));
    }

    let mut headings = Vec::<String>::new();
    for arg in command
        .get_arguments()
        .filter(|arg| !arg.is_positional() && !arg.is_hide_set() && arg.get_id().as_str() != "help")
    {
        let heading = arg
            .get_help_heading()
            .map_or_else(|| "Options".to_owned(), ToOwned::to_owned);
        if !headings.contains(&heading) {
            headings.push(heading);
        }
    }
    if command
        .get_arguments()
        .any(|arg| arg.get_id().as_str() == "help")
    {
        headings.push("Help".into());
    }
    for heading in headings {
        let rows = command
            .get_arguments()
            .filter(|arg| {
                if heading == "Help" {
                    return arg.get_id().as_str() == "help";
                }
                !arg.is_positional()
                    && !arg.is_hide_set()
                    && arg.get_id().as_str() != "help"
                    && arg.get_help_heading().map_or("Options", |value| value) == heading
            })
            .fold(
                Table::headless([
                    Column::untitled(),
                    Column::untitled(),
                    Column::untitled(),
                    Column::untitled(),
                ]),
                |table, arg| {
                    table.row((
                        arg.get_short()
                            .map_or_else(Text::new, |value| Text::new().code(format!("-{value}"))),
                        arg.get_long()
                            .map_or_else(Text::new, |value| Text::new().code(format!("--{value}"))),
                        Text::new().metavar(value_label(arg)),
                        description(arg, detail),
                    ))
                },
            );
        if !rows.is_empty() {
            output = output.section(Section::new(
                heading,
                Document::new().table(rows.stacked_below(NARROW_HELP_WIDTH, 3)),
            ));
        }
    }
    output
}

fn value_label(arg: &clap::Arg) -> String {
    if matches!(
        arg.get_action(),
        clap::ArgAction::SetTrue
            | clap::ArgAction::SetFalse
            | clap::ArgAction::Help
            | clap::ArgAction::Version
    ) {
        return String::new();
    }
    let names = arg.get_value_names().map_or_default(|names| {
        names
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(" ")
    });
    let choices = arg
        .get_possible_values()
        .into_iter()
        .filter(|value| !value.is_hide_set())
        .map(|value| value.get_name().to_owned())
        .collect::<Vec<_>>();
    if choices.is_empty() { names } else { format!("[{}]", choices.join("|")) }
}

/// The help text, `long_help` first at [`Detail::Long`], then `[default: …]`
/// and `[env: …]` notes in muted style. An option marked `hide_env` keeps its
/// variable out of help, as in clap.
fn description(arg: &clap::Arg, detail: Detail) -> Text {
    let help = match detail {
        Detail::Short => arg.get_help(),
        Detail::Long => arg.get_long_help().or_else(|| arg.get_help()),
    };
    let description = help.map_or_else(String::new, ToString::to_string);
    let defaults = arg
        .get_default_values()
        .iter()
        .map(|value| value.to_string_lossy())
        .collect::<Vec<_>>();
    let mut notes = Vec::new();
    if !defaults.is_empty()
        && !matches!(
            arg.get_action(),
            clap::ArgAction::SetTrue | clap::ArgAction::SetFalse
        )
    {
        notes.push(format!("[default: {}]", defaults.join(", ")));
    }
    if let Some(name) = arg.get_env().filter(|_| !arg.is_hide_env_set()) {
        notes.push(format!("[env: {}]", name.to_string_lossy()));
    }
    let mut separator = if description.is_empty() { "" } else { " " };
    let mut text = Text::plain(description);
    for note in notes {
        text = text.text(separator).muted(note);
        separator = " ";
    }
    text
}

#[cfg(test)]
mod tests;
