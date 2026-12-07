//! Single-pass Clap tree walker backing [`CommandCatalog`].

use std::collections::{BTreeMap, BTreeSet};

use clap::Command;
use serde_json::json;

use super::args::{self, ArgumentScope, CommandArgument};
use super::{CommandCatalog, CommandEntry, CommandGroup, CommandHints, CommandMeta, Exposure};
use crate::app::schema;
use crate::parser;

/// Subcommand names that belong to framework meta-verbs and default to
/// `expose.mcp = false`.
const META_VERBS: &[&str] = &["help", "completion", "describe", "skill", "man", "mcp"];

#[derive(Clone, Copy, Eq, PartialEq)]
enum Visibility {
    Visible,
    Hidden,
}

impl Visibility {
    fn from_command(command: &Command) -> Self {
        if command.is_hide_set() { Self::Hidden } else { Self::Visible }
    }

    const fn is_hidden(self) -> bool {
        matches!(self, Self::Hidden)
    }

    const fn merge(self, other: Self) -> Self {
        if self.is_hidden() || other.is_hidden() { Self::Hidden } else { Self::Visible }
    }
}

struct WalkContext<'a> {
    bin: &'a str,
    root: &'a Command,
    reserved: &'a [&'a str],
    meta_map: BTreeMap<&'a [String], &'a CommandMeta>,
    declared_arguments: BTreeMap<String, BTreeSet<String>>,
    groups: Vec<CommandGroup>,
    commands: Vec<CommandEntry>,
}

/// Build a [`CommandCatalog`] by walking `command` once, separating locally
/// declared arguments from inherited globals, and merging any matching
/// [`CommandMeta`].
pub(super) fn build_catalog(
    bin: &str,
    command: &Command,
    reserved: &[&str],
    meta: &[CommandMeta],
) -> CommandCatalog {
    let mut declared_arguments = BTreeMap::new();
    collect_declarations(command, "", &mut declared_arguments);

    let mut built = command.clone();
    built.build();

    let about = built.get_about().map(ToString::to_string);
    let long_about = built
        .get_long_about()
        .map(ToString::to_string)
        .filter(|long| about.as_deref() != Some(long.as_str()));
    let root_arguments = declared_arguments_for(&built, "", &declared_arguments);
    let inherited_globals: Vec<CommandArgument> = root_arguments
        .iter()
        .filter(|argument| argument.scope == ArgumentScope::Global)
        .cloned()
        .collect();

    let meta_map: BTreeMap<&[String], &CommandMeta> =
        meta.iter().map(|entry| (entry.path(), entry)).collect();

    let mut ctx = WalkContext {
        bin,
        root: &built,
        reserved,
        meta_map,
        declared_arguments,
        groups: Vec::new(),
        commands: Vec::new(),
    };

    let root_children = declared_subcommands(&built, "", &ctx.declared_arguments);
    if root_children.is_empty() {
        let entry = build_entry(
            &ctx,
            &built,
            &[],
            Visibility::from_command(&built),
            root_arguments.clone(),
            Vec::new(),
        );
        ctx.commands.push(entry);
    } else {
        let mut path = Vec::new();
        let root_vis = Visibility::from_command(&built);
        for child in root_children {
            path.push(child.get_name().to_owned());
            walk_subcommand(&mut ctx, child, &mut path, root_vis, &inherited_globals);
            path.pop();
        }
    }

    CommandCatalog {
        name: bin.to_owned(),
        version: built.get_version().map(str::to_owned),
        about,
        long_about,
        arguments: root_arguments,
        groups: ctx.groups,
        commands: ctx.commands,
    }
}

fn walk_subcommand(
    ctx: &mut WalkContext<'_>,
    level: &Command,
    path: &mut Vec<String>,
    parent_vis: Visibility,
    inherited_arguments: &[CommandArgument],
) {
    let key = path.join(" ");
    let visibility = parent_vis.merge(Visibility::from_command(level));
    let arguments = declared_arguments_for(level, &key, &ctx.declared_arguments);
    let children = declared_subcommands(level, &key, &ctx.declared_arguments);

    if children.is_empty() {
        let entry = build_entry(
            ctx,
            level,
            path,
            visibility,
            arguments,
            inherited_arguments.to_vec(),
        );
        ctx.commands.push(entry);
        return;
    }

    let about = level.get_about().map(ToString::to_string);
    let long_about = level
        .get_long_about()
        .map(ToString::to_string)
        .filter(|long| about.as_deref() != Some(long.as_str()));
    let mut child_inherited = inherited_arguments.to_vec();
    child_inherited.extend(
        arguments
            .iter()
            .filter(|argument| argument.scope == ArgumentScope::Global)
            .cloned(),
    );

    ctx.groups.push(CommandGroup {
        path: path.clone(),
        about,
        long_about,
        hidden: visibility.is_hidden(),
        aliases: level.get_all_aliases().map(str::to_owned).collect(),
        visible_aliases: level.get_visible_aliases().map(str::to_owned).collect(),
        arguments,
        inherited_arguments: inherited_arguments.to_vec(),
    });

    for child in children {
        path.push(child.get_name().to_owned());
        walk_subcommand(ctx, child, path, visibility, &child_inherited);
        path.pop();
    }
}

fn build_entry(
    ctx: &WalkContext<'_>,
    level: &Command,
    path: &[String],
    visibility: Visibility,
    arguments: Vec<CommandArgument>,
    inherited_arguments: Vec<CommandArgument>,
) -> CommandEntry {
    let path_refs: Vec<&str> = path.iter().map(String::as_str).collect();
    let input_schema =
        schema::input_schema(ctx.root, &path_refs, ctx.reserved).unwrap_or_else(|| {
            json!({
                "type": "object",
                "properties": {},
                "required": [],
                "additionalProperties": false,
            })
        });
    let about = level.get_about().map(ToString::to_string);
    let long_about = level
        .get_long_about()
        .map(ToString::to_string)
        .filter(|long| about.as_deref() != Some(long.as_str()));
    let aliases = level.get_all_aliases().map(str::to_owned).collect();
    let visible_aliases = level.get_visible_aliases().map(str::to_owned).collect();
    let hidden = visibility.is_hidden();
    let is_meta = path
        .first()
        .is_some_and(|first| META_VERBS.contains(&first.as_str()));
    let default_expose = if hidden {
        Exposure::hidden()
    } else if is_meta {
        Exposure::meta()
    } else {
        Exposure::all()
    };
    let meta = ctx.meta_map.get(path).copied();
    let default_mcp_name = if path.is_empty() { ctx.bin.to_owned() } else { path.join("_") };
    CommandEntry {
        path: path.to_vec(),
        about,
        long_about,
        hidden,
        aliases,
        visible_aliases,
        arguments,
        inherited_arguments,
        input_schema,
        output_schema: meta.and_then(|item| item.output_schema.clone()),
        hints: meta.map_or_else(CommandHints::new, |item| item.hints),
        errors: meta.map_or_else(Vec::new, |item| item.errors.clone()),
        examples: meta.map_or_else(Vec::new, |item| item.examples.clone()),
        expose: meta
            .and_then(CommandMeta::exposure)
            .unwrap_or(default_expose),
        mcp_name: meta
            .and_then(|item| item.mcp_name.clone())
            .unwrap_or(default_mcp_name),
        as_resource: meta.is_some_and(|item| item.as_resource),
    }
}

fn collect_declarations(
    command: &Command,
    path: &str,
    declared_arguments: &mut BTreeMap<String, BTreeSet<String>>,
) {
    declared_arguments.insert(
        path.to_owned(),
        command
            .get_arguments()
            .map(|argument| argument.get_id().to_string())
            .collect(),
    );
    for child in command
        .get_subcommands()
        .filter(|child| !parser::is_generated_help(child))
    {
        let next = child_path(path, child.get_name());
        collect_declarations(child, &next, declared_arguments);
    }
}

fn declared_subcommands<'a>(
    command: &'a Command,
    path: &str,
    declared_arguments: &BTreeMap<String, BTreeSet<String>>,
) -> Vec<&'a Command> {
    command
        .get_subcommands()
        .filter(|child| declared_arguments.contains_key(&child_path(path, child.get_name())))
        .collect()
}

fn declared_arguments_for(
    command: &Command,
    path: &str,
    declared_arguments: &BTreeMap<String, BTreeSet<String>>,
) -> Vec<CommandArgument> {
    command
        .get_arguments()
        .filter(|argument| {
            declared_arguments
                .get(path)
                .is_some_and(|ids| ids.contains(argument.get_id().as_str()))
        })
        .map(args::from_clap)
        .collect()
}

fn child_path(path: &str, name: &str) -> String {
    if path.is_empty() { name.to_owned() } else { format!("{path} {name}") }
}
