//! The Usage spec of a clap [`Command`], as KDL nodes.
//!
//! The root command's attributes are top-level nodes, and each subcommand is a
//! `cmd` node. Flags, positional arguments, groups, completions, and
//! subcommands follow in that order. clap's own help and version flags are
//! not in the spec. clap adds them when it builds a command, and the spec is
//! read from the command as declared.

use clap::{Arg, Command, ValueHint};

use super::SpecOptions;
use super::args::{
    Action, Order, Spellings, flag_node, positional_name, positional_node, selector, value_names,
};
use super::kdl::{Document, Node, Value};
use super::plain::plain;

/// The order clap gives a subcommand that sets none.
const DEFAULT_ORDER: usize = 999;

/// The spec of `command`, named `bin`.
///
/// The usage line is rendered last: clap adds its help and version flags
/// while it renders, and every other part reads the command as declared.
///
/// # Panics
///
/// Panics when an argument conflicts with an id that is neither an argument
/// nor a group of its command, as [`Command::get_arg_conflicts_with`] does.
pub(crate) fn document(mut command: Command, bin: &str, options: SpecOptions) -> Document {
    let body = Body::new(&command, options);
    let subcommand_count = body.subcommands.len();
    let mut nodes = Vec::new();
    let mut line = |name: &str, value: Value| {
        let mut node = Node::new(name);
        node.arg(value);
        nodes.push(node);
    };
    line("name", Value::Text(bin.to_owned()));
    line("bin", Value::Text(bin.to_owned()));
    let metadata = [
        ("version", command.get_version().map(str::to_owned)),
        (
            "long_version",
            command.get_long_version().map(str::to_owned),
        ),
        ("about", command.get_about().map(plain)),
        ("long_about", command.get_long_about().map(plain)),
    ];
    for (name, value) in metadata {
        if let Some(value) = value {
            line(name, Value::Text(value));
        }
    }
    line("unknown_flags", Value::Text(body.unknown_flags.to_owned()));
    if command.is_multicall_set() {
        line("multicall", Value::Bool(true));
    }
    let settings = parsing_settings(&command, subcommand_count)
        .into_iter()
        .chain(layout_settings(&command, Scope::Root, subcommand_count));
    for setting in settings {
        match setting {
            Setting::True(name) => line(name, Value::Bool(true)),
            Setting::False(name) => line(name, Value::Bool(false)),
            Setting::Text(name, text) => line(name, Value::Text(text)),
        }
    }
    let usage = plain(&command.render_usage());
    if !usage.is_empty() {
        line("usage", Value::Text(usage));
    }
    nodes.extend(body.into_nodes());
    Document(nodes)
}

/// Whether settings are written for the root command or a subcommand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scope {
    Root,
    Subcommand,
}

/// One command setting the spec records.
#[derive(Debug)]
enum Setting {
    True(&'static str),
    False(&'static str),
    Text(&'static str, String),
}

/// The settings that change how a command parses, in the spec's order.
/// `args_override_self` is written only when off, because the spec's default
/// is on.
fn parsing_settings(command: &Command, subcommand_count: usize) -> Vec<Setting> {
    let has_subcommands = subcommand_count > 0;
    let has_kept = has_subcommands || !command.has_subcommands();
    let has_version = command.get_version().is_some() || command.get_long_version().is_some();
    let mut settings = Vec::new();
    let leading = [
        (
            "external_subcommand",
            command.is_allow_external_subcommands_set(),
        ),
        (
            "arg_required_else_help",
            command.is_arg_required_else_help_set(),
        ),
        ("disable_help_flag", command.is_disable_help_flag_set()),
        (
            "disable_help_subcommand",
            has_subcommands && command.is_disable_help_subcommand_set(),
        ),
        (
            "disable_version_flag",
            has_version && command.is_disable_version_flag_set(),
        ),
        (
            "dont_delimit_trailing_values",
            command.is_dont_delimit_trailing_values_set(),
        ),
    ];
    settings.extend(
        leading
            .into_iter()
            .filter(|(_, on)| *on)
            .map(|(name, _)| Setting::True(name)),
    );
    if !command.is_args_override_self() {
        settings.push(Setting::False("args_override_self"));
    }
    let trailing = [
        (
            "subcommand_negates_reqs",
            has_kept && command.is_subcommand_negates_reqs_set(),
        ),
        (
            "args_conflicts_with_subcommands",
            has_kept && command.is_args_conflicts_with_subcommands_set(),
        ),
        (
            "subcommand_precedence_over_arg",
            has_kept && command.is_subcommand_precedence_over_arg_set(),
        ),
        (
            "allow_missing_positional",
            command.is_allow_missing_positional_set(),
        ),
    ];
    settings.extend(
        trailing
            .into_iter()
            .filter(|(_, on)| *on)
            .map(|(name, _)| Setting::True(name)),
    );
    settings
}

/// The settings that change how a command's help is laid out, in the spec's
/// order. The root records `subcommand_required` only when it has
/// subcommands.
fn layout_settings(command: &Command, scope: Scope, subcommand_count: usize) -> Vec<Setting> {
    let has_kept = subcommand_count > 0 || !command.has_subcommands();
    let required = command.is_subcommand_required_set()
        && match scope {
            Scope::Root => subcommand_count > 0,
            Scope::Subcommand => has_kept,
        };
    let mut settings = Vec::new();
    if required {
        settings.push(Setting::True("subcommand_required"));
    }
    if has_kept && let Some(heading) = command.get_subcommand_help_heading() {
        settings.push(Setting::Text("subcommand_help_heading", heading.to_owned()));
    }
    if has_kept && let Some(name) = command.get_subcommand_value_name() {
        settings.push(Setting::Text("subcommand_value_name", name.to_owned()));
    }
    let switches = [
        ("next_line_help", command.is_next_line_help_set()),
        ("flatten_help", command.is_flatten_help_set()),
    ];
    settings.extend(
        switches
            .into_iter()
            .filter(|(_, on)| *on)
            .map(|(name, _)| Setting::True(name)),
    );
    settings
}

/// What a command holds besides its own attributes, as the nodes the spec
/// writes after them.
#[derive(Debug)]
struct Body {
    flags: Vec<Node>,
    positionals: Vec<Node>,
    groups: Vec<Node>,
    completions: Vec<Node>,
    subcommands: Vec<Node>,
    /// `value` when the command passes an unknown flag on to an argument,
    /// `error` when clap rejects it.
    unknown_flags: &'static str,
}

impl Body {
    /// # Panics
    ///
    /// As [`Command::get_arg_conflicts_with`].
    fn new(command: &Command, options: SpecOptions) -> Self {
        let (positionals, flags): (Vec<&Arg>, Vec<&Arg>) =
            command.get_arguments().partition(|arg| arg.is_positional());
        let flag_order = Order::of(&flags);
        let positional_order = Order::of(&positionals);
        let forwards = command
            .get_arguments()
            .any(|arg| arg.is_allow_hyphen_values_set() || arg.is_trailing_var_arg_set());
        let kept: Vec<&Command> = command
            .get_subcommands()
            .filter(|subcommand| options.keeps_subcommand(subcommand))
            .collect();
        let subcommand_order = if kept
            .iter()
            .all(|subcommand| subcommand.get_display_order() == DEFAULT_ORDER)
        {
            Order::Hidden
        } else {
            Order::Shown
        };
        Self {
            flags: flags
                .into_iter()
                .map(|arg| flag_node(command, arg, flag_order))
                .collect(),
            positionals: positionals
                .into_iter()
                .map(|arg| positional_node(command, arg, positional_order))
                .collect(),
            groups: group_nodes(command),
            completions: completion_nodes(command),
            subcommands: kept
                .into_iter()
                .map(|subcommand| command_node(subcommand, subcommand_order, options))
                .collect(),
            unknown_flags: if forwards { "value" } else { "error" },
        }
    }

    fn into_nodes(self) -> impl Iterator<Item = Node> {
        self.flags
            .into_iter()
            .chain(self.positionals)
            .chain(self.groups)
            .chain(self.completions)
            .chain(self.subcommands)
    }
}

/// # Panics
///
/// As [`Command::get_arg_conflicts_with`].
fn command_node(command: &Command, order: Order, options: SpecOptions) -> Node {
    let body = Body::new(command, options);
    let subcommand_count = body.subcommands.len();
    let mut node = Node::new("cmd");
    node.arg(Value::Word(command.get_name().to_owned()));
    node.enable([("hide", command.is_hide_set())]);
    order.write(&mut node, command.get_display_order());
    let settings = layout_settings(command, Scope::Subcommand, subcommand_count)
        .into_iter()
        .chain(parsing_settings(command, subcommand_count));
    for setting in settings {
        match setting {
            Setting::True(name) => node.prop(name, Value::Bool(true)),
            Setting::False(name) => node.prop(name, Value::Bool(false)),
            Setting::Text(name, text) => node.prop(name, Value::Word(text)),
        }
    }
    let visible: Vec<&str> = command.get_visible_aliases().collect();
    let hidden: Vec<&str> = command
        .get_all_aliases()
        .filter(|alias| !visible.contains(alias))
        .collect();
    if !visible.is_empty() {
        node.child(Node::word_list("alias", &visible));
    }
    if !hidden.is_empty() {
        let mut aliases = Node::word_list("alias", &hidden);
        aliases.enable([("hide", true)]);
        node.child(aliases);
    }
    let texts = [
        (
            "help",
            "long_help",
            command.get_about(),
            command.get_long_about(),
        ),
        (
            "before_help",
            "before_long_help",
            command.get_before_help(),
            command.get_before_long_help(),
        ),
        (
            "after_help",
            "after_long_help",
            command.get_after_help(),
            command.get_after_long_help(),
        ),
    ];
    for (short_key, long_name, short, long) in texts {
        if let Some(short) = short {
            node.prop(short_key, Value::Text(plain(short)));
        }
        if let Some(long) = long {
            node.child(Node::text_line(long_name, plain(long)));
        }
    }
    node.prop("unknown_flags", Value::Text(body.unknown_flags.to_owned()));
    for child in body.into_nodes() {
        node.child(child);
    }
    node
}

/// The groups that state a rule: at least two members, and not both
/// optional and open to several. clap derive adds such an open group for
/// every `Args` struct, which states nothing.
fn group_nodes(command: &Command) -> Vec<Node> {
    let mut nodes = Vec::new();
    for group in command.get_groups() {
        let members: Vec<String> = group
            .get_args()
            .filter_map(|id| command.get_arguments().find(|arg| arg.get_id() == id))
            .filter_map(selector)
            .collect();
        let required = group.is_required_set();
        let multiple = group.clone().is_multiple();
        if members.len() < 2 || (multiple && !required) {
            continue;
        }
        let mut node = Node::new("group");
        node.arg(Value::Text(group.get_id().to_string()));
        for member in members {
            node.arg(Value::Text(member));
        }
        node.enable([("required", required), ("multiple", multiple)]);
        nodes.push(node);
    }
    nodes
}

/// One `complete` node per value name with a value hint the spec names,
/// keyed by the lowercased name. A later argument with the same name
/// replaces the type in place.
fn completion_nodes(command: &Command) -> Vec<Node> {
    let mut completions: Vec<(String, &'static str)> = Vec::new();
    for arg in command.get_arguments() {
        let Some(hint) = hint_type(arg.get_value_hint()) else {
            continue;
        };
        let name = if arg.is_positional() {
            positional_name(arg)
        } else if Action::of(arg).takes_value() {
            value_names(arg)
                .into_iter()
                .next()
                .unwrap_or_else(|| Spellings::of(arg).name())
        } else {
            continue;
        };
        let key = name.to_lowercase();
        match completions.iter_mut().find(|(seen, _)| *seen == key) {
            Some(completion) => completion.1 = hint,
            None => completions.push((key, hint)),
        }
    }
    completions
        .into_iter()
        .map(|(name, hint)| {
            let mut node = Node::text_line("complete", name);
            node.prop("type", Value::Text(hint.to_owned()));
            node
        })
        .collect()
}

/// The spec's completion type for a clap value hint. clap marks
/// `ValueHint` non-exhaustive; a hint added later gets no completion.
#[expect(
    clippy::match_same_arms,
    reason = "Unknown and a hint clap adds later both get no completion"
)]
fn hint_type(hint: ValueHint) -> Option<&'static str> {
    match hint {
        ValueHint::Unknown => None,
        ValueHint::Other => Some("none"),
        ValueHint::AnyPath | ValueHint::FilePath => Some("path"),
        ValueHint::DirPath => Some("dir"),
        ValueHint::ExecutablePath => Some("executable"),
        ValueHint::CommandName | ValueHint::CommandString => Some("command"),
        ValueHint::CommandWithArguments => Some("command_args"),
        ValueHint::Username => Some("username"),
        ValueHint::Hostname => Some("hostname"),
        ValueHint::Url => Some("url"),
        ValueHint::EmailAddress => Some("email"),
        _ => None,
    }
}
