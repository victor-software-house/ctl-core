//! Single-source command catalog derived from Clap commands and optional
//! per-command [`CommandMeta`].
//!
//! One [`CommandCatalog`] feeds `<cli> describe`, `<cli> skill`, `--usage-spec`
//! visibility alignment, short-option audits, operator documentation templates,
//! and the MCP tool and resource registry so flags, defaults, choices, and
//! schemas cannot drift apart.

use std::collections::BTreeSet;

use clap::{Command, CommandFactory};
use serde::Serialize;
use serde_json::Value;

mod args;
mod meta;
mod report;
#[cfg(feature = "skill")]
pub mod skill;
pub(in crate::app) mod support;
mod surface;
mod walk;

pub use args::{ArgumentRequirement, ArgumentScope, CommandArgument};
pub(crate) use meta::examples_section;
pub use meta::{CommandExample, CommandHints, CommandMeta, ErrorKindDoc, ExamplesLayout, Exposure};
pub use report::CatalogReport;
#[cfg(feature = "skill")]
pub(crate) use report::format_hints;
#[cfg(any(feature = "skill", feature = "mcp"))]
pub(crate) use report::required_names;
pub use surface::{SurfaceCase, SurfaceCrawl, SurfaceCrawlBuilder, SurfaceGroup, SurfaceToggle};

/// Non-leaf command group that owns nested subcommands.
///
/// A field can join this struct in a minor release.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[non_exhaustive]
pub struct CommandGroup {
    /// Subcommand path segments below the root.
    pub path: Vec<String>,
    /// Short summary from Clap's `about`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    /// Detailed description from Clap's `long_about`, when distinct from
    /// `about`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub long_about: Option<String>,
    /// Whether Clap marks this group or an ancestor as hidden.
    pub hidden: bool,
    /// All declared aliases, including hidden aliases.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    /// Aliases Clap exposes in help and completion.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub visible_aliases: Vec<String>,
    /// Arguments and flags declared directly on this group command.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub arguments: Vec<CommandArgument>,
    /// Ancestor global arguments this group also accepts, root-first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub inherited_arguments: Vec<CommandArgument>,
}

/// Borrowed view of one top-level subcommand (leaf or group) in Clap
/// declaration order, returned by [`CommandCatalog::top_level`].
///
/// A field can join this struct in a minor release.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[non_exhaustive]
pub struct TopLevelCommand<'a> {
    /// Top-level command name.
    pub name: &'a str,
    /// Short summary from Clap's `about`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub about: Option<&'a str>,
    /// Detailed description from Clap's `long_about`, when distinct from
    /// `about`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub long_about: Option<&'a str>,
    /// Whether Clap hides this command.
    pub hidden: bool,
    /// All declared aliases, including hidden aliases.
    #[serde(skip_serializing_if = "slice_is_empty")]
    pub aliases: &'a [String],
    /// Aliases Clap exposes in help and completion.
    #[serde(skip_serializing_if = "slice_is_empty")]
    pub visible_aliases: &'a [String],
    /// Arguments and flags declared directly on this top-level command.
    #[serde(skip_serializing_if = "slice_is_empty")]
    pub arguments: &'a [CommandArgument],
}

const fn slice_is_empty<T>(slice: &[T]) -> bool {
    slice.is_empty()
}

/// Complete catalog description of one executable leaf command.
///
/// A field can join this struct in a minor release.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[non_exhaustive]
pub struct CommandEntry {
    /// Subcommand path segments (empty for a root-only CLI).
    pub path: Vec<String>,
    /// Short summary from Clap's `about`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    /// Detailed description from Clap's `long_about`, when distinct from
    /// `about`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub long_about: Option<String>,
    /// Whether Clap marks the command as hidden.
    pub hidden: bool,
    /// Visible and all configured aliases on the leaf command.
    pub aliases: Vec<String>,
    /// Aliases Clap exposes in help and completion.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub visible_aliases: Vec<String>,
    /// Arguments and flags declared directly on this command, in Clap order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub arguments: Vec<CommandArgument>,
    /// Ancestor global arguments this command also accepts, root-first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub inherited_arguments: Vec<CommandArgument>,
    /// JSON Schema for the command's arguments (reusing `App::input_schema`).
    pub input_schema: Value,
    /// Optional JSON Schema for the command's serialized output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_schema: Option<Value>,
    /// Behavioral hints for agents and MCP clients.
    pub hints: CommandHints,
    /// Documented error kinds for this command.
    pub errors: Vec<ErrorKindDoc>,
    /// Example invocations for this command.
    pub examples: Vec<CommandExample>,
    /// Surfaces on which this command is exposed.
    pub expose: Exposure,
    /// MCP tool name (`path` joined with `_`, or `CommandMeta::mcp_name`).
    pub mcp_name: String,
    /// Whether the command opts in as an MCP resource when read-only with no
    /// required inputs.
    pub as_resource: bool,
}

impl CommandEntry {
    /// Display string combining `bin` and `self.path`.
    #[must_use]
    pub fn invocation(&self, bin: &str) -> String {
        if self.path.is_empty() {
            bin.to_owned()
        } else {
            format!("{bin} {}", self.path.join(" "))
        }
    }
}

/// Single-source command catalog for one CLI binary.
///
/// Build one via [`App::catalog`](crate::App::catalog), [`Self::for_cli`], or
/// [`Self::from_command`]. A field can join this struct in a minor release.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[non_exhaustive]
pub struct CommandCatalog {
    /// Binary name configured on [`App`](crate::App) or passed to
    /// [`Self::from_command`].
    pub name: String,
    /// Version string declared on the root Clap command, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Root summary declared on the root Clap command, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    /// Root detailed description, when distinct from `about`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub long_about: Option<String>,
    /// Arguments and flags declared directly on the root command.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub arguments: Vec<CommandArgument>,
    /// Non-leaf command groups in declaration order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<CommandGroup>,
    /// Leaf commands in declaration order.
    pub commands: Vec<CommandEntry>,
}

impl CommandCatalog {
    /// Build a catalog directly from a derived Clap parser type `C` under
    /// binary name `bin`, with no [`CommandMeta`] overrides.
    #[must_use]
    pub fn for_cli<C: CommandFactory>(bin: impl Into<String>) -> Self {
        Self::from_command(bin, &C::command())
    }

    /// Build a catalog directly from a Clap [`Command`] tree under binary name
    /// `bin`, with no [`CommandMeta`] overrides.
    #[must_use]
    pub fn from_command(bin: impl Into<String>, command: &Command) -> Self {
        let bin = bin.into();
        walk::build_catalog(&bin, command, &[], &[])
    }

    /// Build a catalog by walking `command` once and merging any matching
    /// [`CommandMeta`].
    pub(crate) fn build(
        bin: &str,
        command: &Command,
        reserved: &[&str],
        meta: &[CommandMeta],
    ) -> Self {
        walk::build_catalog(bin, command, reserved, meta)
    }

    /// Look up one leaf command entry by its exact path segments.
    #[must_use]
    pub fn command(&self, path: &[&str]) -> Option<&CommandEntry> {
        self.commands
            .iter()
            .find(|entry| path_eq(&entry.path, path))
    }

    /// Look up one command group by its exact path segments.
    #[must_use]
    pub fn group(&self, path: &[&str]) -> Option<&CommandGroup> {
        self.groups.iter().find(|group| path_eq(&group.path, path))
    }

    /// Return top-level subcommands (both leaves and groups) in Clap
    /// declaration order.
    ///
    /// Empty for a root-only CLI with no subcommands.
    #[must_use]
    pub fn top_level(&self) -> Vec<TopLevelCommand<'_>> {
        let mut seen = BTreeSet::new();
        let mut result = Vec::new();
        for entry in &self.commands {
            let Some(first) = entry.path.first() else {
                continue;
            };
            if !seen.insert(first.as_str()) {
                continue;
            }
            let (about, long_about, hidden, aliases, visible_aliases, arguments) =
                if entry.path.len() == 1 {
                    (
                        entry.about.as_deref(),
                        entry.long_about.as_deref(),
                        entry.hidden,
                        entry.aliases.as_slice(),
                        entry.visible_aliases.as_slice(),
                        entry.arguments.as_slice(),
                    )
                } else if let Some(group) = self.group(&[first.as_str()]) {
                    (
                        group.about.as_deref(),
                        group.long_about.as_deref(),
                        group.hidden,
                        group.aliases.as_slice(),
                        group.visible_aliases.as_slice(),
                        group.arguments.as_slice(),
                    )
                } else {
                    continue;
                };
            result.push(TopLevelCommand {
                name: first.as_str(),
                about,
                long_about,
                hidden,
                aliases,
                visible_aliases,
                arguments,
            });
        }
        result
    }

    /// Long flags that have no short, as `(command path, long name)`.
    ///
    /// The root path is empty. Inherited globals are reported once on their
    /// declaring command. Hidden flags are included so a long-only option
    /// cannot hide from the audit. [`FormatLong`](crate::flags::FormatLong) and
    /// [`ColorLong`](crate::flags::ColorLong) leave `--format` / `--color`
    /// without shorts on purpose; pass those tokens to
    /// [`Self::require_shorts`].
    #[must_use]
    pub fn long_options_without_short(&self) -> Vec<(String, String)> {
        let mut missing = Vec::new();
        args::collect_missing_shorts("", &self.arguments, &mut missing);
        for group in &self.groups {
            let path = group.path.join(" ");
            args::collect_missing_shorts(&path, &group.arguments, &mut missing);
        }
        for entry in &self.commands {
            if entry.path.is_empty() {
                continue;
            }
            let path = entry.path.join(" ");
            args::collect_missing_shorts(&path, &entry.arguments, &mut missing);
        }
        missing
    }

    /// Fail when any long option has no visible short, except tokens in
    /// `allow`.
    ///
    /// A root allowance is the displayed long option (`--format`). A nested
    /// allowance includes its command path (`status --archived`).
    ///
    /// # Errors
    ///
    /// Returns a message listing every long option without a short outside
    /// `allow`.
    pub fn require_shorts<'a>(
        &self,
        allow: impl IntoIterator<Item = &'a str>,
    ) -> Result<(), String> {
        args::check_require_shorts(self.long_options_without_short(), allow)
    }

    /// Return a copy containing only commands visible to `<cli> describe`.
    #[must_use]
    pub fn for_describe(&self) -> Self {
        self.filtered(|entry| entry.expose.describe)
    }

    /// Return a copy containing only commands exposed to MCP clients.
    #[must_use]
    pub fn for_mcp(&self) -> Self {
        self.filtered(|entry| entry.expose.mcp)
    }

    /// Iterate commands exposed to `<cli> skill`.
    pub fn skill_commands(&self) -> impl Iterator<Item = &CommandEntry> {
        self.commands.iter().filter(|entry| entry.expose.skill)
    }

    /// Iterate commands exposed as MCP tools.
    pub fn mcp_tools(&self) -> impl Iterator<Item = &CommandEntry> {
        self.commands.iter().filter(|entry| entry.expose.mcp)
    }

    fn filtered(&self, predicate: impl Fn(&CommandEntry) -> bool) -> Self {
        let commands: Vec<CommandEntry> = self
            .commands
            .iter()
            .filter(|entry| predicate(entry))
            .cloned()
            .collect();
        let groups: Vec<CommandGroup> = self
            .groups
            .iter()
            .filter(|group| {
                commands
                    .iter()
                    .any(|entry| entry.path.starts_with(&group.path))
            })
            .cloned()
            .collect();
        Self {
            name: self.name.clone(),
            version: self.version.clone(),
            about: self.about.clone(),
            long_about: self.long_about.clone(),
            arguments: self.arguments.clone(),
            groups,
            commands,
        }
    }
}

fn path_eq(stored: &[String], query: &[&str]) -> bool {
    stored.len() == query.len() && stored.iter().zip(query).all(|(left, right)| left == right)
}
