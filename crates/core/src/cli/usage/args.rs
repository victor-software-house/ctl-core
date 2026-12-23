//! Flag and positional argument KDL nodes for the Usage spec.

use clap::builder::PossibleValue;
use clap::{Arg, ArgAction, Command};

use super::kdl::{Atom, Node};
use super::plain::plain;

/// Whether nodes write their display order. clap numbers every argument as
/// it is declared, so the spec writes the numbers only when they reorder a
/// list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Order {
    Shown,
    Hidden,
}

impl Order {
    pub(super) fn of(args: &[&Arg]) -> Self {
        if args.is_sorted_by_key(|arg| arg.get_display_order()) {
            Self::Hidden
        } else {
            Self::Shown
        }
    }

    pub(super) fn write(self, node: &mut Node, order: usize) {
        match self {
            Self::Shown => node.prop("display_order", Atom::Number(order)),
            Self::Hidden => {}
        }
    }
}

/// How an argument's action reads in the spec.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    /// Takes a value each time; `Append` also collects them.
    TakesArg {
        collects: bool,
    },
    /// A switch with no value. `negates` marks clap's `SetFalse`.
    Switch {
        negates: bool,
    },
    Count,
    /// One of clap's own actions, by its spec name.
    Builtin(&'static str),
}

impl Action {
    /// clap marks `ArgAction` non-exhaustive. An action added later takes one
    /// value when clap says it takes values, and is a switch otherwise.
    pub(super) fn of(arg: &Arg) -> Self {
        match arg.get_action() {
            ArgAction::Set => Self::TakesArg { collects: false },
            ArgAction::Append => Self::TakesArg { collects: true },
            ArgAction::SetTrue => Self::Switch { negates: false },
            ArgAction::SetFalse => Self::Switch { negates: true },
            ArgAction::Count => Self::Count,
            ArgAction::Help => Self::Builtin("help"),
            ArgAction::HelpShort => Self::Builtin("help_short"),
            ArgAction::HelpLong => Self::Builtin("help_long"),
            ArgAction::Version => Self::Builtin("version"),
            action if action.takes_values() => Self::TakesArg { collects: false },
            _ => Self::Switch { negates: false },
        }
    }

    pub(super) fn takes_argument(self) -> bool {
        match self {
            Self::TakesArg { collects: _ } => true,
            Self::Switch { negates: _ } | Self::Count | Self::Builtin(_) => false,
        }
    }

    fn repeats(self) -> bool {
        match self {
            Self::TakesArg { collects } => collects,
            Self::Count => true,
            Self::Switch { negates: _ } | Self::Builtin(_) => false,
        }
    }
}

/// A flag's spellings: the visible ones in its declaration, the hidden ones
/// in an `alias` child.
#[derive(Debug)]
pub(super) struct Spellings {
    shorts: Vec<char>,
    hidden_shorts: Vec<char>,
    longs: Vec<String>,
    hidden_longs: Vec<String>,
}

impl Spellings {
    pub(super) fn of(arg: &Arg) -> Self {
        let shorts = arg.get_short_and_visible_aliases().unwrap_or_default();
        let hidden_shorts = arg
            .get_all_short_aliases()
            .unwrap_or_default()
            .into_iter()
            .filter(|short| !shorts.contains(short))
            .collect();
        let longs: Vec<String> = arg
            .get_long_and_visible_aliases()
            .unwrap_or_default()
            .into_iter()
            .map(str::to_owned)
            .collect();
        let hidden_longs = arg
            .get_all_aliases()
            .unwrap_or_default()
            .into_iter()
            .filter(|long| !longs.iter().any(|visible| visible == long))
            .map(str::to_owned)
            .collect();
        Self {
            shorts,
            hidden_shorts,
            longs,
            hidden_longs,
        }
    }

    /// The flag's name: its first long spelling, else its first short one.
    pub(super) fn name(&self) -> String {
        let long = self.longs.iter().chain(&self.hidden_longs).next().cloned();
        let short = || {
            self.shorts
                .iter()
                .chain(&self.hidden_shorts)
                .next()
                .map(char::to_string)
        };
        long.or_else(short).unwrap_or_default()
    }

    /// For a `SetFalse` flag with one long spelling and no short one, take
    /// that spelling out as the flag's negation, `--<long>`.
    fn take_negation(&mut self, action: Action) -> Option<String> {
        let single = self.shorts.is_empty()
            && self.hidden_shorts.is_empty()
            && self.longs.len().saturating_add(self.hidden_longs.len()) == 1;
        if action != (Action::Switch { negates: true }) || !single {
            return None;
        }
        let long = self
            .longs
            .pop()
            .or_else(|| self.hidden_longs.first().cloned())?;
        Some(format!("--{long}"))
    }

    /// The declaration: the visible spellings, after `name:` when the first
    /// of them does not already name the flag.
    fn declaration(&self, name: &str) -> String {
        let forms: Vec<String> = self
            .shorts
            .iter()
            .map(|short| format!("-{short}"))
            .chain(self.longs.iter().map(|long| format!("--{long}")))
            .collect();
        let forms = forms.join(" ");
        let named = match (self.longs.first(), self.shorts.first()) {
            (Some(long), _) => long == name,
            (None, Some(short)) => short.to_string() == name,
            (None, None) => false,
        };
        if named {
            forms
        } else if forms.is_empty() {
            format!("{name}:")
        } else {
            format!("{name}: {forms}")
        }
    }

    fn hidden_node(&self) -> Option<Node> {
        if self.hidden_shorts.is_empty() && self.hidden_longs.is_empty() {
            return None;
        }
        let mut node = Node::new("alias");
        for short in &self.hidden_shorts {
            node.arg(Atom::Text(format!("-{short}")));
        }
        for long in &self.hidden_longs {
            node.arg(Atom::Text(format!("--{long}")));
        }
        node.enable([("hide", true)]);
        Some(node)
    }
}

/// # Panics
///
/// As [`write_conflicts`].
pub(super) fn flag_node(command: &Command, arg: &Arg, order: Order) -> Node {
    let action = Action::of(arg);
    let mut spellings = Spellings::of(arg);
    let name = spellings.name();
    let negation = spellings.take_negation(action);
    let value = action
        .takes_argument()
        .then(|| ArgSpec::of_flag(command, arg, action, &name));
    let mut node = Node::new("flag");
    node.arg(Atom::Word(spellings.declaration(&name)));
    if let Some(help) = arg.get_help() {
        node.prop("help", Atom::Text(plain(help)));
    }
    if let Some(aliases) = spellings.hidden_node() {
        node.child(aliases);
    }
    if let Some(long_help) = arg.get_long_help() {
        node.child(Node::text_line("long_help", plain(long_help)));
    }
    node.enable([
        ("required", arg.is_required_set()),
        ("var", action.repeats()),
        ("hide", arg.is_hide_set()),
    ]);
    node.enable(hidden_parts(arg));
    node.enable([
        ("global", arg.is_global_set()),
        ("count", action == Action::Count),
    ]);
    if let Action::Builtin(name) = action {
        node.prop("action", Atom::Text(name.to_owned()));
    }
    node.enable([
        (
            "allow_hyphen_values",
            value.is_some() && arg.is_allow_hyphen_values_set(),
        ),
        (
            "allow_negative_numbers",
            value.as_ref().is_some_and(|value| value.negative_numbers),
        ),
    ]);
    if let Some(terminator) = value.as_ref().and_then(|value| value.terminator.clone()) {
        node.prop("value_terminator", Atom::Text(terminator));
    }
    if let Some(negation) = negation {
        node.prop("negate", Atom::Text(negation));
    }
    write_conflicts(&mut node, command, arg);
    node.enable([
        ("exclusive", arg.is_exclusive_set()),
        ("require_equals", arg.is_require_equals_set()),
        (
            "value_optional",
            value.is_some()
                && arg
                    .get_num_args()
                    .is_some_and(|range| range.min_values() == 0 && range.max_values() > 0),
        ),
    ]);
    if let Some(heading) = arg.get_help_heading() {
        node.prop("help_heading", Atom::Text(heading.to_owned()));
    }
    order.write(&mut node, arg.get_display_order());
    write_defaults(&mut node, arg, Atom::Word);
    if let Some(value) = value {
        node.child(value.node(arg));
    }
    node
}

/// # Panics
///
/// As [`write_conflicts`].
pub(super) fn positional_node(command: &Command, arg: &Arg, order: Order) -> Node {
    let value = ArgSpec::of_positional(command, arg);
    let label = value.label();
    let misreading = value.misreading(&label);
    let mut node = Node::new("arg");
    node.arg(Atom::Word(label));
    if let Some(help) = arg.get_help() {
        node.prop("help", Atom::Text(plain(help)));
    }
    if let Some(long_help) = arg.get_long_help() {
        node.prop("help_long", Atom::Text(plain(long_help)));
    }
    if !value.required {
        node.prop("required", Atom::Bool(false));
    }
    if value.dash == Dash::Automatic {
        node.prop("double_dash", Atom::Word("automatic".to_owned()));
    }
    if misreading.double_dash {
        node.prop("double_dash", Atom::Word("optional".to_owned()));
    }
    value.write_shape(&mut node);
    misreading.write_single(&mut node);
    node.enable([("hide", arg.is_hide_set())]);
    node.enable(hidden_parts(arg));
    write_conflicts(&mut node, command, arg);
    write_defaults(&mut node, arg, Atom::Text);
    if let Some(heading) = arg.get_help_heading() {
        node.prop("help_heading", Atom::Text(heading.to_owned()));
    }
    order.write(&mut node, arg.get_display_order());
    if let Some(names) = misreading.names_node(&value.name) {
        node.child(names);
    }
    if let Some(choices) = choices_node(arg) {
        node.child(choices);
    }
    node
}

/// The parts of an argument's help it hides, as spec property names.
fn hidden_parts(arg: &Arg) -> [(&'static str, bool); 6] {
    [
        ("hide_default_value", arg.is_hide_default_value_set()),
        ("hide_env", arg.is_hide_env_set()),
        ("hide_env_values", arg.is_hide_env_values_set()),
        ("hide_possible_values", arg.is_hide_possible_values_set()),
        ("hide_short_help", arg.is_hide_short_help_set()),
        ("hide_long_help", arg.is_hide_long_help_set()),
    ]
}

/// Where a value sits relative to `--`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Dash {
    /// Before or after `--`.
    Optional,
    /// Only after `--`: clap's `last`.
    Required,
    /// Takes the rest of the line, dashes included: clap's
    /// `trailing_var_arg`.
    Automatic,
}

/// The value an argument takes: a positional itself, or a flag's `arg`
/// child.
#[derive(Debug)]
struct ArgSpec {
    name: String,
    names: Vec<String>,
    required: bool,
    repeats: bool,
    bounds: Option<Bounds>,
    delimiter: Option<char>,
    negative_numbers: bool,
    terminator: Option<String>,
    dash: Dash,
}

/// How many values one occurrence takes, when that can be more than one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Bounds {
    min: usize,
    /// `None` when clap sets no upper bound.
    max: Option<usize>,
}

impl ArgSpec {
    fn of_flag(command: &Command, arg: &Arg, action: Action, flag: &str) -> Self {
        let names = value_names(arg);
        let delimiter = arg.get_value_delimiter();
        let bounds = bounds(arg, names.len());
        let repeats = delimiter.is_some()
            || action.repeats()
            || arg
                .get_num_args()
                .is_some_and(|range| range.max_values() > 1)
            || bounds.is_some();
        Self {
            name: names.first().cloned().unwrap_or_else(|| flag.to_owned()),
            names,
            required: true,
            repeats,
            bounds,
            delimiter: delimiter.filter(char::is_ascii),
            negative_numbers: negative_numbers(command, arg),
            terminator: repeats
                .then(|| arg.get_value_terminator().map(ToString::to_string))
                .flatten(),
            dash: Dash::Optional,
        }
    }

    fn of_positional(command: &Command, arg: &Arg) -> Self {
        let names = value_names(arg);
        let delimiter = arg.get_value_delimiter();
        let bounds = bounds(arg, names.len());
        let repeats = delimiter.is_some() || Action::of(arg).repeats() || bounds.is_some();
        let dash = if arg.is_last_set() {
            Dash::Required
        } else if arg.is_trailing_var_arg_set() {
            Dash::Automatic
        } else {
            Dash::Optional
        };
        Self {
            name: positional_name(arg),
            names,
            required: arg.is_required_set(),
            repeats,
            bounds,
            delimiter: delimiter.filter(char::is_ascii),
            negative_numbers: negative_numbers(command, arg),
            terminator: repeats
                .then(|| arg.get_value_terminator().map(ToString::to_string))
                .flatten(),
            dash,
        }
    }

    /// The value count when every occurrence takes the same number of values,
    /// more than one.
    fn fixed_count(&self) -> Option<usize> {
        self.bounds
            .filter(|bounds| self.repeats && bounds.max == Some(bounds.min) && bounds.min > 1)
            .map(|bounds| bounds.min)
    }

    /// The usage placeholder: `<name>` when required and `[name]` when not.
    /// A repeating value adds `…`, a fixed count writes one placeholder per
    /// slot, and a value that only follows `--` starts with `--` and a space.
    fn label(&self) -> String {
        let fixed = self.fixed_count();
        let after_dash = |text: String| match self.dash {
            Dash::Required => format!("-- {text}"),
            Dash::Optional | Dash::Automatic => text,
        };
        if self.names.len() > 1 || fixed.is_some() {
            let slots = if self.names.len() > 1 {
                self.names.clone()
            } else {
                vec![self.name.clone(); fixed.unwrap_or(1)]
            };
            let placeholders: Vec<String> = slots.iter().map(|slot| self.wrap(slot)).collect();
            return after_dash(placeholders.join(" "));
        }
        let label = self.wrap(&after_dash(self.name.clone()));
        if self.repeats { format!("{label}…") } else { label }
    }

    fn wrap(&self, text: &str) -> String {
        if self.required { format!("<{text}>") } else { format!("[{text}]") }
    }

    /// Write how many values the argument takes and how they are read.
    fn write_shape(&self, node: &mut Node) {
        node.enable([("var", self.repeats)]);
        if let Some(bounds) = self.bounds {
            node.prop("var_min", Atom::Number(bounds.min));
            if let Some(max) = bounds.max {
                node.prop("var_max", Atom::Number(max));
            }
        }
        if let Some(delimiter) = self.delimiter {
            node.prop("delimiter", Atom::Text(delimiter.to_string()));
        }
        node.enable([("allow_negative_numbers", self.negative_numbers)]);
        if let Some(terminator) = &self.terminator {
            node.prop("value_terminator", Atom::Text(terminator.clone()));
        }
    }

    /// What mise would read into `label`, this value's [`label`](Self::label),
    /// beyond the name clap means.
    fn misreading(&self, label: &str) -> Misreading {
        let one_name = self.names.len() <= 1 && self.fixed_count().is_none();
        let placeholders = one_name && splits_into_placeholders(label);
        Misreading {
            placeholders,
            ellipsis: !placeholders
                && !self.repeats
                && (self.name.ends_with("...") || self.name.ends_with('…')),
            double_dash: match self.dash {
                Dash::Optional => self.name.starts_with("-- "),
                Dash::Required | Dash::Automatic => false,
            },
        }
    }

    /// The `arg` child of a flag that takes a value.
    ///
    /// A flag's value keeps a name that starts with `--` and a space. mise
    /// reads that prefix as a value that only follows `--`, which changes
    /// nothing for a flag's value.
    fn node(&self, arg: &Arg) -> Node {
        let label = self.label();
        let misreading = self.misreading(&label);
        let mut node = Node::new("arg");
        node.arg(Atom::Word(label));
        self.write_shape(&mut node);
        misreading.write_single(&mut node);
        if let Some(names) = misreading.names_node(&self.name) {
            node.child(names);
        }
        if let Some(choices) = choices_node(arg) {
            node.child(choices);
        }
        node
    }
}

/// What mise would read into a value's label beyond the name clap means.
///
/// mise parses an `arg` name as usage syntax, and clap gives a value name no
/// syntax at all. mise reads three forms as more than a name:
///
/// - a label that splits into several `<…>` or `[…]` words, as that many
///   values;
/// - a name that ends in `...` or `…`, as variadic;
/// - a name that starts with `--` and a space, as a value that only follows
///   `--`.
///
/// mise applies an argument's properties after it parses the name, so a
/// property states clap's meaning again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Misreading {
    placeholders: bool,
    ellipsis: bool,
    double_dash: bool,
}

impl Misreading {
    /// Write `var=#false` when the label would read as more than one value.
    fn write_single(self, node: &mut Node) {
        if self.placeholders || self.ellipsis {
            node.prop("var", Atom::Bool(false));
        }
    }

    /// A `value_names` child holding `name` whole, when the label would split
    /// into placeholders. mise takes the argument's name from it.
    fn names_node(self, name: &str) -> Option<Node> {
        self.placeholders.then(|| {
            let mut node = Node::new("value_names");
            node.arg(Atom::Word(name.to_owned()));
            node
        })
    }
}

/// Whether mise reads `label` as several placeholders: a label holding ASCII
/// whitespace that splits into two words or more, each enclosed in `<…>` or
/// in `[…]`.
fn splits_into_placeholders(label: &str) -> bool {
    let enclosed = |word: &str| {
        (word.starts_with('<') && word.ends_with('>'))
            || (word.starts_with('[') && word.ends_with(']'))
    };
    label.bytes().any(|byte| byte.is_ascii_whitespace())
        && label.split_whitespace().count() > 1
        && label.split_whitespace().all(enclosed)
}

/// The value count clap reads per occurrence, when it can be more than one.
/// A delimiter gives none: clap counts raw words before it splits them, so
/// a range would count something else than the spec.
fn bounds(arg: &Arg, names: usize) -> Option<Bounds> {
    if arg.get_value_delimiter().is_some() {
        return None;
    }
    let Some(range) = arg.get_num_args() else {
        return (names > 1).then_some(Bounds {
            min: names,
            max: Some(names),
        });
    };
    let max = range.max_values();
    (max > 1).then(|| Bounds {
        min: range.min_values(),
        max: (max != usize::MAX).then_some(max),
    })
}

fn negative_numbers(command: &Command, arg: &Arg) -> bool {
    arg.is_allow_negative_numbers_set() || command.is_allow_negative_numbers_set()
}

/// The value names the spec can write: all of them for a fixed count with
/// one name per slot, else the first.
pub(super) fn value_names(arg: &Arg) -> Vec<String> {
    let names: Vec<String> = arg
        .get_value_names()
        .unwrap_or_default()
        .iter()
        .map(ToString::to_string)
        .collect();
    let one_per_slot = arg.get_value_delimiter().is_none()
        && arg.get_num_args().is_none_or(|range| {
            range.min_values() == names.len() && range.max_values() == names.len()
        });
    if names.len() <= 1 || one_per_slot {
        names
    } else {
        names.into_iter().take(1).collect()
    }
}

/// A positional's name: its first value name, else its id.
pub(super) fn positional_name(arg: &Arg) -> String {
    value_names(arg)
        .into_iter()
        .next()
        .unwrap_or_else(|| arg.get_id().to_string())
}

/// How the spec refers to an argument from another one: `--long`, `-s`, or
/// a positional's name.
pub(super) fn selector(arg: &Arg) -> Option<String> {
    match (arg.get_long(), arg.get_short()) {
        (Some(long), _) => Some(format!("--{long}")),
        (None, Some(short)) => Some(format!("-{short}")),
        (None, None) => arg.is_positional().then(|| positional_name(arg)),
    }
}

/// Write what `arg` conflicts with: one selector as a property when it reads
/// back as one, else a `conflicts` child.
///
/// # Panics
///
/// Panics when `arg` conflicts with an id that is neither an argument nor a
/// group of `command`, as [`Command::get_arg_conflicts_with`] does.
fn write_conflicts(node: &mut Node, command: &Command, arg: &Arg) {
    let mut conflicts: Vec<String> = command
        .get_arg_conflicts_with(arg)
        .into_iter()
        .filter_map(selector)
        .collect();
    if conflicts.len() > 1 || conflicts.first().is_some_and(|only| !fits_property(only)) {
        node.child(Node::text_list("conflicts", conflicts));
    } else if let Some(only) = conflicts.pop() {
        node.prop("conflicts", Atom::Text(only));
    }
}

/// Whether a selector written as a property reads back as one selector. A
/// value of several words, one of them dashed, reads as a list of flags.
fn fits_property(selector: &str) -> bool {
    let mut words = selector.split_whitespace();
    words.nth(1).is_none()
        || !selector
            .split_whitespace()
            .any(|word| word.starts_with('-'))
}

/// Write `arg`'s defaults: one as a property built by `value`, several as a
/// `default` child with a node per value. clap splits a default on the
/// value delimiter, so each part is one value.
fn write_defaults(node: &mut Node, arg: &Arg, value: fn(String) -> Atom) {
    let delimiter = arg.get_value_delimiter();
    let mut defaults: Vec<String> = Vec::new();
    for default in arg.get_default_values() {
        let default = default.to_string_lossy();
        match delimiter {
            Some(delimiter) => defaults.extend(default.split(delimiter).map(str::to_owned)),
            None => defaults.push(default.into_owned()),
        }
    }
    if defaults.len() > 1 {
        let mut list = Node::new("default");
        for default in &defaults {
            list.child(Node::new(default));
        }
        node.child(list);
    } else if let Some(only) = defaults.pop() {
        node.prop("default", value(only));
    }
}

/// The possible values: bare words when none has help, a hidden flag, or an
/// alias, else a `choice` child each.
fn choices_node(arg: &Arg) -> Option<Node> {
    let values = arg.get_possible_values();
    if values.is_empty() {
        return None;
    }
    let detailed = values.iter().any(|value| {
        value.get_help().is_some()
            || value.is_hide_set()
            || value.get_name_and_aliases().nth(1).is_some()
    });
    let mut node = Node::new("choices");
    for value in &values {
        if detailed {
            node.child(choice_node(value));
        } else {
            node.arg(Atom::Word(value.get_name().to_owned()));
        }
    }
    node.enable([("ignore_case", arg.is_ignore_case_set())]);
    Some(node)
}

/// One possible value. clap never shows a possible value's alias in help, so
/// each alias is hidden.
fn choice_node(value: &PossibleValue) -> Node {
    let mut node = Node::new("choice");
    node.arg(Atom::Text(value.get_name().to_owned()));
    if let Some(help) = value.get_help() {
        node.prop("help", Atom::Text(plain(help)));
    }
    node.enable([("hide", value.is_hide_set())]);
    for alias in value.get_name_and_aliases().skip(1) {
        let mut alias_node = Node::text_line("alias", alias.to_owned());
        alias_node.enable([("hide", true)]);
        node.child(alias_node);
    }
    node
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::splits_into_placeholders;

    #[rstest]
    #[case::nested_angles("<<A> <B>>")]
    #[case::nested_brackets("[[A] [B]]")]
    #[case::two_angles("<A> <B>")]
    #[case::angle_and_bracket("<A> [B]")]
    fn enclosed_word_label_splits(#[case] split: &str) {
        assert!(splits_into_placeholders(split), "{split:?} should split");
    }

    #[rstest]
    #[case::single_angle("<X>")]
    #[case::bracket_wrapping_angles("[<A> <B>]")]
    #[case::angle_wrapping_brackets("<[A] [B]>")]
    #[case::spaced_words("<A B>")]
    #[case::dashed_words("<-- X>")]
    #[case::ellipsis("<x...>")]
    #[case::nbsp_separated("<A>\u{a0}<B>")]
    fn non_split_label_stays_whole(#[case] whole: &str) {
        assert!(
            !splits_into_placeholders(whole),
            "{whole:?} should not split"
        );
    }
}
