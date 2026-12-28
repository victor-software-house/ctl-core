//! JSON Schema for the keys an input document accepts on one command.
//!
//! Calls [`usable`] and [`named`] so the
//! keys in the schema match what reading a document accepts.

use std::{
    any::TypeId,
    collections::{BTreeSet, HashMap},
};

use clap::{Arg, ArgAction, Command, Id};
use serde_json::{Map, Number, Value};

pub(in crate::app) mod arg_filter;

use self::arg_filter::{named, usable};

#[derive(Clone, Copy)]
enum ScalarShape {
    Bool,
    Integer,
    Number,
    String,
}

#[derive(Clone, Copy)]
enum Multiplicity {
    Single,
    Array,
}

/// JSON Schema object for the command at `path`, or `None` when `path` names
/// no subcommand (including Clap's generated `help` subcommand).
pub(in crate::app) fn input_schema(
    command: &Command,
    path: &[&str],
    reserved: &[&str],
) -> Option<Value> {
    path.iter()
        .try_fold(command, |level, segment| level.find_subcommand(segment))?;
    let mut built = command.clone();
    built.build();
    let level = path
        .iter()
        .try_fold(&built, |level, segment| level.find_subcommand(segment))?;

    let positionals_allowed =
        !level.is_allow_missing_positional_set() && !level.get_positionals().any(Arg::is_last_set);

    let mut entries: Vec<(String, &Arg)> = Vec::new();
    for arg in level.get_arguments() {
        if !usable(arg, reserved) {
            continue;
        }
        if !matches!(
            arg.get_action(),
            ArgAction::SetTrue | ArgAction::Count | ArgAction::Set | ArgAction::Append
        ) {
            continue;
        }
        let key = if arg.is_positional() {
            if !positionals_allowed {
                continue;
            }
            arg.get_id().as_str()
        } else {
            let Some(long) = arg.get_long() else {
                continue;
            };
            long
        };
        if named(level, key, reserved).is_none_or(|found| found.get_id() != arg.get_id()) {
            continue;
        }
        entries.push((key.to_owned(), arg));
    }

    let mut properties = Map::new();
    let mut required = Vec::new();
    let mut id_to_key: HashMap<&Id, &str> = HashMap::with_capacity(entries.len());

    for &(ref key, arg) in &entries {
        id_to_key.insert(arg.get_id(), key.as_str());
        properties.insert(key.clone(), Value::Object(property_schema(key, arg)));
        if arg.is_required_set() {
            required.push(key.clone());
        }
    }
    required.sort();
    let required: Vec<Value> = required.into_iter().map(Value::String).collect();

    let (conflicts, one_of) = cross_arg_markers(level, &entries, &id_to_key);

    let mut root = Map::new();
    root.insert("type".to_owned(), Value::String("object".to_owned()));
    root.insert("properties".to_owned(), Value::Object(properties));
    root.insert("required".to_owned(), Value::Array(required));
    root.insert("additionalProperties".to_owned(), Value::Bool(false));
    if !conflicts.is_empty() {
        let pairs = conflicts
            .into_iter()
            .map(|(left, right)| Value::Array(vec![Value::String(left), Value::String(right)]))
            .collect();
        root.insert("x-ctl-conflicts".to_owned(), Value::Array(pairs));
    }
    if !one_of.is_empty() {
        let groups = one_of
            .into_iter()
            .map(|keys| Value::Array(keys.into_iter().map(Value::String).collect()))
            .collect();
        root.insert("x-ctl-one-of".to_owned(), Value::Array(groups));
    }
    Some(Value::Object(root))
}

fn property_schema(key: &str, arg: &Arg) -> Map<String, Value> {
    let action = arg.get_action();
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "clap::ArgAction is non-exhaustive and all other actions serialize as string properties"
    )]
    let (kind, multiplicity, mut schema) = match action {
        ArgAction::SetTrue => (ScalarShape::Bool, Multiplicity::Single, typed("boolean")),
        ArgAction::Count => (
            ScalarShape::Integer,
            Multiplicity::Single,
            integer_bounds(Some(0), Some(255)),
        ),
        ArgAction::Set | ArgAction::Append => {
            let (kind, item) = value_schema(arg);
            let appends = matches!(action, ArgAction::Append);
            let delimiter = arg.get_value_delimiter().is_some();
            let per_use = arg.get_num_args().map_or(1, |range| range.max_values());
            if appends || delimiter || per_use > 1 {
                let mut array = typed("array");
                array.insert("items".to_owned(), Value::Object(item));
                (kind, Multiplicity::Array, array)
            } else {
                (kind, Multiplicity::Single, item)
            }
        }
        _ => (ScalarShape::String, Multiplicity::Single, typed("string")),
    };

    if let Some(description) = arg
        .get_long_help()
        .or_else(|| arg.get_help())
        .map(ToString::to_string)
        .filter(|text| !text.is_empty())
    {
        schema.insert("description".to_owned(), Value::String(description));
    }

    if let [single] = arg.get_default_values()
        && let Some(text) = single.to_str()
        && let Some(default) = parse_default(text, kind, multiplicity, arg.get_value_delimiter())
    {
        schema.insert("default".to_owned(), default);
    }

    if arg.is_positional() {
        let rank = arg.get_index().map_or(0, |index| index.saturating_sub(1));
        schema.insert("x-ctl-positional".to_owned(), Value::from(rank));
    } else {
        schema.insert("x-ctl-flag".to_owned(), Value::String(format!("--{key}")));
    }

    schema
}

fn value_schema(arg: &Arg) -> (ScalarShape, Map<String, Value>) {
    let type_id = arg.get_value_parser().type_id();
    if type_id == TypeId::of::<bool>() {
        return (ScalarShape::Bool, typed("boolean"));
    }
    let choices: Vec<Value> = arg
        .get_possible_values()
        .into_iter()
        .filter(|possible| !possible.is_hide_set())
        .map(|possible| Value::String(possible.get_name().to_owned()))
        .collect();
    if choices.is_empty() {
        match type_id {
            id if id == TypeId::of::<f32>() || id == TypeId::of::<f64>() => {
                (ScalarShape::Number, typed("number"))
            }
            id if id == TypeId::of::<u8>() => (
                ScalarShape::Integer,
                integer_bounds(Some(0), Some(i64::from(u8::MAX))),
            ),
            id if id == TypeId::of::<i8>() => (
                ScalarShape::Integer,
                integer_bounds(Some(i64::from(i8::MIN)), Some(i64::from(i8::MAX))),
            ),
            id if id == TypeId::of::<u16>() => (
                ScalarShape::Integer,
                integer_bounds(Some(0), Some(i64::from(u16::MAX))),
            ),
            id if id == TypeId::of::<i16>() => (
                ScalarShape::Integer,
                integer_bounds(Some(i64::from(i16::MIN)), Some(i64::from(i16::MAX))),
            ),
            id if id == TypeId::of::<u32>() => (
                ScalarShape::Integer,
                integer_bounds(Some(0), Some(i64::from(u32::MAX))),
            ),
            id if id == TypeId::of::<i32>() => (
                ScalarShape::Integer,
                integer_bounds(Some(i64::from(i32::MIN)), Some(i64::from(i32::MAX))),
            ),
            id if id == TypeId::of::<u64>()
                || id == TypeId::of::<usize>()
                || id == TypeId::of::<u128>() =>
            {
                (ScalarShape::Integer, integer_bounds(Some(0), None))
            }
            id if id == TypeId::of::<i64>()
                || id == TypeId::of::<isize>()
                || id == TypeId::of::<i128>() =>
            {
                (ScalarShape::Integer, integer_bounds(None, None))
            }
            _ => (ScalarShape::String, typed("string")),
        }
    } else {
        let mut schema = typed("string");
        schema.insert("enum".to_owned(), Value::Array(choices));
        (ScalarShape::String, schema)
    }
}

fn typed(name: &str) -> Map<String, Value> {
    let mut map = Map::new();
    map.insert("type".to_owned(), Value::String(name.to_owned()));
    map
}

fn integer_bounds(min: Option<i64>, max: Option<i64>) -> Map<String, Value> {
    let mut map = typed("integer");
    if let Some(min) = min {
        map.insert("minimum".to_owned(), Value::from(min));
    }
    if let Some(max) = max {
        map.insert("maximum".to_owned(), Value::from(max));
    }
    map
}

fn parse_scalar(text: &str, kind: ScalarShape) -> Option<Value> {
    match kind {
        ScalarShape::Bool => match text {
            "true" => Some(Value::Bool(true)),
            "false" => Some(Value::Bool(false)),
            _ => None,
        },
        ScalarShape::Integer => text
            .parse::<i64>()
            .ok()
            .map(Value::from)
            .or_else(|| text.parse::<u64>().ok().map(Value::from)),
        ScalarShape::Number => text
            .parse::<f64>()
            .ok()
            .and_then(Number::from_f64)
            .map(Value::Number),
        ScalarShape::String => Some(Value::String(text.to_owned())),
    }
}

fn parse_default(
    text: &str,
    kind: ScalarShape,
    multiplicity: Multiplicity,
    delimiter: Option<char>,
) -> Option<Value> {
    match multiplicity {
        Multiplicity::Single => parse_scalar(text, kind),
        Multiplicity::Array => {
            if let Some(delimiter) = delimiter {
                let items = text
                    .split(delimiter)
                    .map(|part| parse_scalar(part, kind))
                    .collect::<Option<Vec<_>>>()?;
                Some(Value::Array(items))
            } else {
                Some(Value::Array(vec![parse_scalar(text, kind)?]))
            }
        }
    }
}

fn cross_arg_markers(
    level: &Command,
    entries: &[(String, &Arg)],
    id_to_key: &HashMap<&Id, &str>,
) -> (BTreeSet<(String, String)>, BTreeSet<Vec<String>>) {
    let mut conflicts = BTreeSet::new();
    let mut one_of = BTreeSet::new();

    for &(ref key, arg) in entries {
        for other in level.get_arg_conflicts_with(arg) {
            if let Some(&other_key) = id_to_key.get(other.get_id())
                && other_key != key.as_str()
            {
                insert_pair(&mut conflicts, key.as_str(), other_key);
            }
        }
        if arg.is_exclusive_set() {
            for (other_key, _) in entries {
                if other_key != key {
                    insert_pair(&mut conflicts, key.as_str(), other_key.as_str());
                }
            }
        }
    }

    for group in level.get_groups() {
        let mut member_ids = Vec::new();
        let mut visited = Vec::new();
        unroll_group(level, group.get_id(), &mut member_ids, &mut visited);
        let keys: Vec<String> = member_ids
            .iter()
            .filter_map(|id| id_to_key.get(id).copied())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(str::to_owned)
            .collect();
        if !group.clone().is_multiple() {
            for (index, left) in keys.iter().enumerate() {
                for right in keys.iter().skip(index + 1) {
                    insert_pair(&mut conflicts, left.as_str(), right.as_str());
                }
            }
        }
        if group.is_required_set() && !keys.is_empty() {
            one_of.insert(keys);
        }
    }

    (conflicts, one_of)
}

fn unroll_group(level: &Command, id: &Id, out: &mut Vec<Id>, visited: &mut Vec<Id>) {
    if visited.contains(id) {
        return;
    }
    visited.push(id.clone());
    if let Some(group) = level.get_groups().find(|group| group.get_id() == id) {
        for member in group.get_args() {
            unroll_group(level, member, out, visited);
        }
    } else {
        out.push(id.clone());
    }
}

fn insert_pair(conflicts: &mut BTreeSet<(String, String)>, a: &str, b: &str) {
    if a < b {
        conflicts.insert((a.to_owned(), b.to_owned()));
    } else if b < a {
        conflicts.insert((b.to_owned(), a.to_owned()));
    }
}
