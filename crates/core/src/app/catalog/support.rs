//! Catalog, `describe`, `skill`, `--usage-spec`, and MCP builders and hooks
//! kept out of `app.rs` so the core lifecycle file stays compact.

#[cfg(feature = "mcp-unixd")]
use std::env;
#[cfg(any(
    feature = "describe",
    feature = "skill",
    feature = "man",
    feature = "mcp-unixd"
))]
use std::ffi::OsString;
#[cfg(feature = "skill")]
use std::fmt::Write as _;
#[cfg(any(feature = "describe", feature = "skill", feature = "man"))]
use std::num::NonZeroU8;
#[cfg(any(
    feature = "describe",
    feature = "skill",
    feature = "man",
    feature = "mcp-unixd"
))]
use std::process::ExitCode;

#[cfg(feature = "mcp")]
use anyhow::Result;
#[cfg(any(feature = "describe", feature = "skill", feature = "man"))]
use clap::{Arg, ArgAction};
#[cfg(feature = "describe")]
use clap::{Args as _, FromArgMatches};
use clap::{Command, CommandFactory, Parser};

use crate::app::App;
#[cfg(any(feature = "describe", feature = "skill", feature = "man"))]
use crate::app::error_body::similarity;

/// Whether a built-in framework verb (`describe`, `skill`, `man`, `mcp`) is
/// active.
#[cfg(any(
    feature = "describe",
    feature = "skill",
    feature = "man",
    feature = "mcp-unixd"
))]
#[derive(Clone, Copy, Eq, PartialEq)]
pub(in crate::app) enum BuiltinVerb {
    Enabled,
    Disabled,
}

#[cfg(any(
    feature = "describe",
    feature = "skill",
    feature = "man",
    feature = "mcp-unixd"
))]
impl BuiltinVerb {
    pub(in crate::app) const fn is_enabled(self) -> bool {
        matches!(self, Self::Enabled)
    }
}
#[cfg(any(feature = "describe", feature = "skill", feature = "man"))]
use crate::app::CommandError;
#[cfg(feature = "describe")]
use crate::app::requested_format;
#[cfg(feature = "describe")]
use crate::catalog::CatalogReport;
#[cfg(feature = "skill")]
use crate::catalog::skill::{SkillCheckError, SkillCheckPolicy, SkillDoc};
use crate::catalog::{CommandCatalog, CommandMeta};
#[cfg(any(feature = "skill", feature = "man", feature = "mcp"))]
use crate::color::ColorMode;
#[cfg(feature = "describe")]
use crate::flags::OutputArgs;
#[cfg(feature = "describe")]
use crate::format::FormatName;
#[cfg(any(
    feature = "describe",
    feature = "skill",
    feature = "man",
    feature = "mcp"
))]
use crate::format::PRETTY;
#[cfg(any(feature = "describe", feature = "skill", feature = "man"))]
use crate::help;
#[cfg(feature = "man")]
use crate::man;
#[cfg(feature = "mcp-unixd")]
use crate::mcp::unixd::McpDaemonConfig;
#[cfg(feature = "mcp-unixd")]
use crate::mcp::unixd_cli;
#[cfg(feature = "mcp")]
use crate::mcp::{McpPolicy, McpServer};
#[cfg(any(feature = "describe", feature = "skill", feature = "man"))]
use crate::parser;
#[cfg(feature = "usage")]
use crate::usage;
#[cfg(any(feature = "skill", feature = "man"))]
use crate::view;
#[cfg(feature = "mcp")]
use crate::view::Respond;
#[cfg(any(
    feature = "describe",
    feature = "skill",
    feature = "man",
    feature = "mcp"
))]
use crate::view::View;

#[cfg(any(feature = "describe", feature = "skill", feature = "man"))]
const USAGE_EXIT: NonZeroU8 = NonZeroU8::MIN.saturating_add(1);

#[cfg(feature = "mcp")]
pub(crate) struct AppMcpState {
    pub(crate) policy: McpPolicy,
    #[cfg(feature = "mcp-unixd")]
    pub(crate) builtin_enabled: BuiltinVerb,
    #[cfg(feature = "mcp-unixd")]
    pub(crate) daemon: McpDaemonConfig,
}

#[cfg(feature = "mcp")]
impl AppMcpState {
    pub(crate) fn new() -> Self {
        Self {
            policy: McpPolicy::new(),
            #[cfg(feature = "mcp-unixd")]
            builtin_enabled: BuiltinVerb::Enabled,
            #[cfg(feature = "mcp-unixd")]
            daemon: McpDaemonConfig::new(),
        }
    }
}

impl<C> App<C> {
    /// Attach per-command metadata ([`CommandMeta`]) for `catalog`, `describe`,
    /// `skill`, `--usage-spec`, and MCP registration.
    #[must_use]
    pub fn command_meta(mut self, meta: CommandMeta) -> Self {
        self.command_meta.push(meta);
        self
    }

    /// Disable the built-in `<cli> describe [path...]` subcommand.
    #[cfg(feature = "describe")]
    #[must_use]
    pub const fn without_describe(mut self) -> Self {
        self.describe_enabled = BuiltinVerb::Disabled;
        self
    }

    /// Disable the built-in `<cli> skill` subcommand.
    #[cfg(feature = "skill")]
    #[must_use]
    pub const fn without_skill(mut self) -> Self {
        self.skill_enabled = BuiltinVerb::Disabled;
        self
    }

    /// Configure the progressive [`SkillDoc`] served by `<cli> skill` and
    /// `ctl://<bin>/skill`.
    #[cfg(feature = "skill")]
    #[must_use]
    pub fn skill(mut self, doc: SkillDoc) -> Self {
        self.skill_doc = doc;
        self
    }

    /// Borrow the configured [`SkillDoc`].
    #[cfg(feature = "skill")]
    #[must_use]
    pub const fn skill_doc(&self) -> &SkillDoc {
        &self.skill_doc
    }

    /// Disable the built-in `<cli> man [path...]` subcommand.
    #[cfg(feature = "man")]
    #[must_use]
    pub const fn without_man(mut self) -> Self {
        self.man_enabled = BuiltinVerb::Disabled;
        self
    }

    /// Replace how `--usage-spec` writes the spec while keeping the
    /// short-circuit and the stdout write. The `render` callback receives the
    /// declared Clap command and the requested task name, and returns the
    /// document text.
    #[cfg(feature = "usage")]
    #[must_use]
    pub fn usage_spec(mut self, render: impl Fn(Command, &str) -> String + 'static) -> Self {
        self.render_usage = Box::new(render);
        self
    }

    /// Configure how `--usage-spec` renders the Clap command tree, for example
    /// omitting hidden subcommands via
    /// [`usage::HiddenCommands::Omit`].
    #[cfg(feature = "usage")]
    #[must_use]
    pub fn usage_options(mut self, options: usage::SpecOptions) -> Self {
        self.render_usage = Box::new(move |command, bin| usage::spec_with(command, bin, options));
        self
    }

    /// Configure MCP tool naming, response byte cap, and read-only resource
    /// exposure.
    #[cfg(feature = "mcp")]
    #[must_use]
    pub fn mcp_policy(mut self, policy: McpPolicy) -> Self {
        self.mcp.policy = policy;
        self
    }

    /// Disable the built-in `<cli> mcp` command tree served by
    /// [`Self::run_mcp`] and [`Self::run_mcp_from`].
    #[cfg(feature = "mcp-unixd")]
    #[must_use]
    pub const fn without_mcp(mut self) -> Self {
        self.mcp.builtin_enabled = BuiltinVerb::Disabled;
        self
    }

    /// Configure the single-daemon MCP socket, limits, and service installer
    /// settings used by [`Self::run_mcp`] and [`Self::run_mcp_from`].
    #[cfg(feature = "mcp-unixd")]
    #[must_use]
    pub fn mcp_daemon(mut self, config: McpDaemonConfig) -> Self {
        self.mcp.daemon = config;
        self
    }
}

impl<C> App<C>
where
    C: Parser + CommandFactory,
{
    /// Build the single-source [`CommandCatalog`] for this CLI from its Clap
    /// command tree and registered [`CommandMeta`].
    #[must_use]
    pub fn catalog(&self) -> CommandCatalog {
        let command = self.formats.augment(C::command());
        #[cfg(feature = "input-document")]
        let command = self.with_input_flags(command);
        let reserved: Vec<&str> = self.formats.shorthands().map(|(long, _)| long).collect();
        CommandCatalog::build(&self.bin, &command, &reserved, &self.command_meta)
    }

    /// Validate this CLI's [`SkillDoc`] against its live [`CommandCatalog`].
    ///
    /// # Errors
    ///
    /// Returns [`SkillCheckError`] when frontmatter, topic slugs, usage
    /// examples, or the complexity-scaled line budget fail validation.
    #[cfg(feature = "skill")]
    pub fn verify_skill(&self) -> Result<(), SkillCheckError> {
        self.skill_doc.check(&self.catalog())
    }

    /// Validate this CLI's [`SkillDoc`] with an explicit [`SkillCheckPolicy`].
    ///
    /// # Errors
    ///
    /// Returns [`SkillCheckError`] when any enabled check fails.
    #[cfg(feature = "skill")]
    pub fn verify_skill_with(&self, policy: SkillCheckPolicy) -> Result<(), SkillCheckError> {
        self.skill_doc.check_with(&self.catalog(), policy)
    }

    /// Validate this CLI's [`SkillDoc`] and assert that `committed` matches
    /// `<cli> skill --stub` byte for byte.
    ///
    /// # Errors
    ///
    /// Returns [`SkillCheckError`] on contract violations or stub drift.
    #[cfg(feature = "skill")]
    pub fn verify_skill_stub(&self, committed: &str) -> Result<(), SkillCheckError> {
        self.skill_doc.check_stub(&self.catalog(), committed)
    }

    /// Construct a transport-agnostic [`McpServer`] wired to this CLI's
    /// [`CommandCatalog`] and in-process `execute` handler.
    #[cfg(feature = "mcp")]
    #[must_use]
    pub fn mcp_server<F, T>(self, execute: F) -> McpServer<C, F, T>
    where
        F: Fn(C) -> Result<T>,
        T: Respond,
    {
        let command = self.formats.augment(C::command());
        let command = self.with_input_flags(command);
        let reserved: Vec<&str> = self.formats.shorthands().map(|(long, _)| long).collect();
        let catalog = CommandCatalog::build(&self.bin, &command, &reserved, &self.command_meta);
        let render_options = self
            .configured_view(View::new(&PRETTY, ColorMode::Never))
            .render_options()
            .color(ColorMode::Never);
        McpServer::new(
            self.bin,
            command,
            self.formats,
            self.input_conflicts,
            &render_options,
            catalog,
            self.mcp.policy,
            #[cfg(feature = "skill")]
            self.skill_doc,
            execute,
        )
    }

    /// Run against process argv, dispatching `<cli> mcp` (`--stdio`,
    /// `--in-process`, `serve`, `install`, `uninstall`) through `unixd` and
    /// delegating every other invocation to [`Self::run_from`].
    ///
    /// # Panics
    ///
    /// Panics under the same command-tree invariants as [`Self::run`].
    #[cfg(feature = "mcp-unixd")]
    #[must_use = "return it from main, or the command exits 0"]
    pub fn run_mcp<F, T>(self, execute: F) -> ExitCode
    where
        C: 'static,
        F: Fn(C) -> Result<T> + Send + Sync + 'static,
        T: Respond + 'static,
    {
        self.run_mcp_from(env::args_os(), execute)
    }

    /// Run against explicit argv with built-in `<cli> mcp` dispatch over
    /// `unixd`.
    ///
    /// # Panics
    ///
    /// Panics under the same command-tree invariants as [`Self::run_from`].
    #[cfg(feature = "mcp-unixd")]
    #[must_use = "return it from main, or the command exits 0"]
    pub fn run_mcp_from<F, T>(
        self,
        args: impl IntoIterator<Item = impl Into<OsString>>,
        execute: F,
    ) -> ExitCode
    where
        C: 'static,
        F: Fn(C) -> Result<T> + Send + Sync + 'static,
        T: Respond + 'static,
    {
        let raw = args.into_iter().map(Into::into).collect::<Vec<_>>();
        unixd_cli::run_mcp_dispatch(self, raw, execute)
    }
}

/// Hide subcommands marked `expose.cli == false` in [`CommandMeta`]
/// before CLI help rendering and parsing.
pub(in crate::app) fn apply_cli_visibility(command: &mut Command, meta: &[CommandMeta]) {
    for item in meta {
        let Some(exposure) = item.exposure() else {
            continue;
        };
        if exposure.cli || item.path().is_empty() {
            continue;
        }
        if let Some(target) = find_subcommand_mut(command, item.path()) {
            *target = target.clone().hide(true);
        }
    }
}

/// Hide subcommands marked `expose.usage_spec == false` in [`CommandMeta`]
/// before rendering `--usage-spec`.
#[cfg(feature = "usage")]
pub(in crate::app) fn apply_usage_visibility(command: &mut Command, meta: &[CommandMeta]) {
    for item in meta {
        let Some(exposure) = item.exposure() else {
            continue;
        };
        if exposure.usage_spec || item.path().is_empty() {
            continue;
        }
        if let Some(target) = find_subcommand_mut(command, item.path()) {
            *target = target.clone().hide(true);
        }
    }
}

fn find_subcommand_mut<'a>(mut level: &'a mut Command, path: &[String]) -> Option<&'a mut Command> {
    for segment in path {
        level = level.find_subcommand_mut(segment.as_str())?;
    }
    Some(level)
}

#[cfg(feature = "describe")]
pub(in crate::app) fn try_run_describe<C>(
    app: &App<C>,
    command: &Command,
    raw: &[OsString],
    words: &[String],
) -> Option<ExitCode>
where
    C: Parser + CommandFactory,
{
    if !app.describe_enabled.is_enabled()
        || words.get(1).map(String::as_str) != Some("describe")
        || command.find_subcommand("describe").is_some()
    {
        return None;
    }
    let describe_cmd = build_describe_command(app, command);
    let (sub_raw, sub_words) = builtin_sub_argv(&app.bin, "describe", raw);

    let parsed = parser::parsed_output(describe_cmd.clone(), &sub_raw);
    let named = parsed.matches.as_ref().and_then(|matches| {
        requested_format(&describe_cmd, matches, &app.formats).unwrap_or(Some(FormatName::JSON))
    });
    let raw_request = View::requested(named, parsed.color);
    let raw_view = app.configured_view(
        app.resolve(&raw_request)
            .unwrap_or_else(|_| View::new(&PRETTY, parsed.color)),
    );
    if let Some(code) = try_emit_builtin_help(app, &describe_cmd, &sub_words, &raw_view) {
        return Some(code);
    }

    let error_view = app.parse_error_view(&sub_raw, &raw_request, parsed.color);
    let selected = parsed.matches.as_ref();
    let parse_cmd = parser::apply_defaults(describe_cmd.clone());
    let matches = match parse_cmd.try_get_matches_from(&sub_raw) {
        Ok(matches) => matches,
        Err(error) => {
            return Some(app.clap_error(&error, &error_view, &sub_words, &describe_cmd, selected));
        }
    };
    let requested = match requested_format(&describe_cmd, &matches, &app.formats) {
        Ok(requested) => requested,
        Err(error) => {
            return Some(app.clap_error(&error, &error_view, &sub_words, &describe_cmd, selected));
        }
    };
    let output_args = match OutputArgs::from_arg_matches(&matches) {
        Ok(args) => args,
        Err(error) => {
            return Some(app.clap_error(&error, &error_view, &sub_words, &describe_cmd, selected));
        }
    };
    let view = app.configured_view(output_args.view().with_request(requested));
    let view = match app.resolve(&view) {
        Ok(view) => view,
        Err(error) => return Some(app.failed(&raw_view, &anyhow::Error::new(error))),
    };

    let path: Vec<&str> = matches
        .get_many::<String>("path")
        .map_or_default(|values| values.map(String::as_str).collect());
    let catalog = app.catalog();
    let report = if path.is_empty() {
        CatalogReport::Catalog(catalog.for_describe())
    } else if let Some(entry) = catalog.command(&path).filter(|entry| entry.expose.describe) {
        CatalogReport::Command {
            bin: app.bin.clone(),
            entry: entry.clone(),
        }
    } else {
        let joined = path.join(" ");
        let message = unknown_command_message(&joined, &describe_candidates(&catalog));
        let error = anyhow::Error::new(
            CommandError::new(message)
                .exit_code(USAGE_EXIT)
                .code("usage"),
        );
        return Some(app.failed(&view, &error));
    };
    Some(match view.show_paged(&report) {
        Ok(code) => code,
        Err(error) => app.written(Err(error), ExitCode::FAILURE),
    })
}

#[cfg(feature = "describe")]
fn build_describe_command<C>(app: &App<C>, root: &Command) -> Command {
    let base = copy_version(
        Command::new("describe")
            .bin_name(format!("{} describe", app.bin))
            .about("Describe commands, input schemas, hints, and error kinds")
            .arg(
                Arg::new("path")
                    .value_name("PATH")
                    .help("Command path segments to inspect")
                    .action(ArgAction::Append),
            ),
        root,
    );
    let base = OutputArgs::augment_args(base);
    app.formats.augment(base)
}

#[cfg(any(feature = "describe", feature = "skill", feature = "man"))]
fn copy_version(mut target: Command, root: &Command) -> Command {
    if let Some(version) = root.get_version() {
        target = target.version(version.to_owned());
    }
    if let Some(long_version) = root.get_long_version() {
        target = target.long_version(long_version.to_owned());
    }
    target
}

#[cfg(any(feature = "describe", feature = "skill", feature = "man"))]
fn builtin_sub_argv(bin: &str, name: &str, raw: &[OsString]) -> (Vec<OsString>, Vec<String>) {
    let mut sub_raw = Vec::with_capacity(raw.len().saturating_sub(1));
    sub_raw.push(OsString::from(format!("{bin} {name}")));
    sub_raw.extend(raw.iter().skip(2).cloned());
    let sub_words = sub_raw
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    (sub_raw, sub_words)
}

#[cfg(any(feature = "describe", feature = "skill", feature = "man"))]
fn try_emit_builtin_help<C>(
    app: &App<C>,
    cmd: &Command,
    words: &[String],
    view: &View,
) -> Option<ExitCode> {
    match help::try_emit_grouped(cmd, words, &view.render_options(), &[], None) {
        Ok(true) => Some(ExitCode::SUCCESS),
        Ok(false) => None,
        Err(error) => Some(app.written(Err(error), ExitCode::SUCCESS)),
    }
}

#[cfg(any(feature = "describe", feature = "man"))]
fn unknown_command_message(query: &str, candidates: &[String]) -> String {
    let refs: Vec<&str> = candidates.iter().map(String::as_str).collect();
    let suggestions = similarity::rank_candidates(query, &refs, 3);
    if suggestions.is_empty() {
        format!("unknown command `{query}`")
    } else {
        format!(
            "unknown command `{query}`; did you mean {}?",
            similarity::format_backtick_suggestions(&suggestions)
        )
    }
}

#[cfg(feature = "describe")]
fn describe_candidates(catalog: &CommandCatalog) -> Vec<String> {
    catalog
        .commands
        .iter()
        .filter(|entry| entry.expose.describe && !entry.path.is_empty())
        .map(|entry| entry.path.join(" "))
        .collect()
}

#[cfg(feature = "man")]
fn man_candidates(catalog: &CommandCatalog) -> Vec<String> {
    let mut out: Vec<String> = catalog
        .commands
        .iter()
        .filter(|entry| !entry.hidden && !entry.path.is_empty())
        .map(|entry| entry.path.join(" "))
        .collect();
    out.extend(
        catalog
            .groups
            .iter()
            .filter(|group| !group.hidden && !group.path.is_empty())
            .map(|group| group.path.join(" ")),
    );
    out
}

#[cfg(feature = "skill")]
pub(in crate::app) fn try_run_skill<C>(
    app: &App<C>,
    command: &Command,
    raw: &[OsString],
    words: &[String],
) -> Option<ExitCode>
where
    C: Parser + CommandFactory,
{
    if !app.skill_enabled.is_enabled()
        || words.get(1).map(String::as_str) != Some("skill")
        || command.find_subcommand("skill").is_some()
    {
        return None;
    }
    let skill_cmd = build_skill_command(&app.bin, command);
    let (sub_raw, sub_words) = builtin_sub_argv(&app.bin, "skill", raw);
    let raw_view = app.configured_view(View::new(&PRETTY, ColorMode::Auto));
    if let Some(code) = try_emit_builtin_help(app, &skill_cmd, &sub_words, &raw_view) {
        return Some(code);
    }
    let parse_cmd = parser::apply_defaults(skill_cmd.clone());
    let matches = match parse_cmd.try_get_matches_from(&sub_raw) {
        Ok(matches) => matches,
        Err(error) => {
            let view = app.configured_view(View::new(&PRETTY, ColorMode::Never));
            return Some(app.clap_error(&error, &view, &sub_words, &skill_cmd, None));
        }
    };
    let catalog = app.catalog();
    let rendered = if matches.get_flag("stub") {
        app.skill_doc.render_stub(&catalog)
    } else if matches.get_flag("topics") {
        app.skill_doc.render_topics_index(&catalog)
    } else if matches.get_flag("full") {
        if matches.get_flag("frontmatter") {
            app.skill_doc.render_full_with_frontmatter(&catalog)
        } else {
            app.skill_doc.render_full(&catalog)
        }
    } else if let Some(topic) = matches.get_one::<String>("topic") {
        let Some(rendered) = app.skill_doc.render_topic(&catalog, topic) else {
            let view = app.configured_view(View::new(&PRETTY, ColorMode::Auto));
            let message = unknown_topic_message(&app.bin, topic, &app.skill_doc);
            let error = anyhow::Error::new(
                CommandError::new(message)
                    .exit_code(USAGE_EXIT)
                    .code("usage"),
            );
            return Some(app.failed(&view, &error));
        };
        rendered
    } else if matches.get_flag("frontmatter") {
        app.skill_doc.render_guide_with_frontmatter(&catalog)
    } else {
        app.skill_doc.render_guide(&catalog)
    };
    Some(app.written(
        view::pager::write_paged(rendered.as_bytes()),
        ExitCode::SUCCESS,
    ))
}

#[cfg(feature = "skill")]
fn build_skill_command(bin: &str, root: &Command) -> Command {
    copy_version(
        Command::new("skill")
            .bin_name(format!("{bin} skill"))
            .about("Print the progressive agent skill guide or a deep-dive topic")
            .arg(
                Arg::new("topic")
                    .value_name("TOPIC")
                    .help("Deep-dive topic slug to print")
                    .conflicts_with_all(["stub", "frontmatter", "full", "topics"]),
            )
            .arg(
                Arg::new("stub")
                    .long("stub")
                    .help("Emit the portable Tier 1 SKILL.md stub with agentskills.io frontmatter")
                    .action(ArgAction::SetTrue)
                    .conflicts_with_all(["frontmatter", "full", "topics"]),
            )
            .arg(
                Arg::new("frontmatter")
                    .long("frontmatter")
                    .help("Prepend agentskills.io YAML frontmatter to the live guide")
                    .action(ArgAction::SetTrue)
                    .conflicts_with_all(["stub", "topics"]),
            )
            .arg(
                Arg::new("full")
                    .long("full")
                    .help("Emit the live guide expanded with per-command inputs and every topic")
                    .action(ArgAction::SetTrue)
                    .conflicts_with_all(["stub", "topics"]),
            )
            .arg(
                Arg::new("topics")
                    .long("topics")
                    .help("List available deep-dive skill topics")
                    .action(ArgAction::SetTrue)
                    .conflicts_with_all(["stub", "frontmatter", "full"]),
            ),
        root,
    )
}

#[cfg(feature = "skill")]
fn unknown_topic_message(bin: &str, query: &str, doc: &SkillDoc) -> String {
    let suggestions = doc.suggest_topics(query);
    let mut message = if suggestions.is_empty() {
        format!("unknown skill topic `{query}`")
    } else {
        format!(
            "unknown skill topic `{query}`; did you mean {}?",
            similarity::format_backtick_suggestions(&suggestions)
        )
    };
    if doc.topics().is_empty() {
        let _ = write!(message, "; `{bin}` registers no deep-dive topics");
    } else {
        let names: Vec<&str> = doc.topics().iter().map(|item| item.slug.as_str()).collect();
        let _ = write!(message, " (available: {})", names.join(", "));
    }
    message
}

#[cfg(feature = "man")]
pub(in crate::app) fn try_run_man<C>(
    app: &App<C>,
    command: &Command,
    raw: &[OsString],
    words: &[String],
) -> Option<ExitCode>
where
    C: Parser + CommandFactory,
{
    if !app.man_enabled.is_enabled()
        || words.get(1).map(String::as_str) != Some("man")
        || command.find_subcommand("man").is_some()
    {
        return None;
    }
    let man_cmd = copy_version(
        Command::new("man")
            .bin_name(format!("{} man", app.bin))
            .about("Emit roff man(1) pages from the command catalog")
            .arg(
                Arg::new("path")
                    .value_name("PATH")
                    .help("Optional command path segments to render")
                    .action(ArgAction::Append),
            ),
        command,
    );
    let (sub_raw, sub_words) = builtin_sub_argv(&app.bin, "man", raw);
    let raw_view = app.configured_view(View::new(&PRETTY, ColorMode::Auto));
    if let Some(code) = try_emit_builtin_help(app, &man_cmd, &sub_words, &raw_view) {
        return Some(code);
    }
    let parse_cmd = parser::apply_defaults(man_cmd.clone());
    let matches = match parse_cmd.try_get_matches_from(&sub_raw) {
        Ok(matches) => matches,
        Err(error) => {
            let view = app.configured_view(View::new(&PRETTY, ColorMode::Never));
            return Some(app.clap_error(&error, &view, &sub_words, &man_cmd, None));
        }
    };
    let path: Vec<&str> = matches
        .get_many::<String>("path")
        .map_or_default(|values| values.map(String::as_str).collect());
    let catalog = app.catalog();
    let page = if path.is_empty() {
        man::render_root(&catalog)
    } else if let Some(entry) = catalog.command(&path).filter(|entry| !entry.hidden) {
        man::render_command(&catalog, entry)
    } else if let Some(group) = catalog.group(&path).filter(|group| !group.hidden) {
        man::render_group(&catalog, group)
    } else {
        let view = app.configured_view(View::new(&PRETTY, ColorMode::Auto));
        let joined = path.join(" ");
        let message = unknown_command_message(&joined, &man_candidates(&catalog));
        let error = anyhow::Error::new(
            CommandError::new(message)
                .exit_code(USAGE_EXIT)
                .code("usage"),
        );
        return Some(app.failed(&view, &error));
    };
    Some(app.written(
        view::write_stdout(page.content.as_bytes()),
        ExitCode::SUCCESS,
    ))
}

#[cfg(test)]
mod tests;
