//! Execution lifecycle for [`App`]: argument parsing, built-in verb dispatch,
//! input-document joining, error reporting, and result delivery.

use std::{
    env,
    ffi::OsString,
    io::{self, IsTerminal as _, Write as _},
    process::ExitCode,
};

use anyhow::Result;
use clap::{ArgMatches, Command, CommandFactory, Parser, error::ErrorKind};

#[cfg(not(feature = "skill"))]
use super::catalog::ExamplesLayout;
#[cfg(feature = "input-document")]
use super::document;
#[cfg(feature = "input-document")]
use super::schema;
use super::{
    AgentHelpSetting, App, AutoSuggestions,
    catalog::{CommandExample, examples_section, support as catalog_support},
    error_body::{self, command_error::CommandError, similarity, suggest},
    format_select::{self, exit_code, is_clap_display, requested_format},
};
#[cfg(all(
    feature = "diagnostics",
    any(
        feature = "input-yaml",
        feature = "input-json",
        feature = "input-jsonc",
        feature = "input-toml"
    )
))]
use crate::diagnostic::SecretFieldMatcher;
#[cfg(feature = "diagnostics")]
use crate::diagnostic::{Diagnostic, DiagnosticError};
#[cfg(any(
    feature = "input-document",
    all(
        feature = "diagnostics",
        any(
            feature = "input-yaml",
            feature = "input-json",
            feature = "input-jsonc",
            feature = "input-toml"
        )
    )
))]
use crate::input::InputError;
#[cfg(feature = "usage")]
use crate::usage;
use crate::{
    color::ColorMode,
    document::Section,
    flags,
    format::{FormatName, PRETTY, format_prefix, unknown_stream_default},
    github_actions,
    help::{self, AgentHelp, HelpExamples, HelpExtras},
    model::ErrorBody,
    parser, render,
    view::{self, Respond, View},
};

/// The `kind` value of a parse error's JSON envelope when Clap reports a
/// usage error.
const USAGE_KIND: &str = "usage";

impl<C> App<C>
where
    C: Parser + CommandFactory,
{
    /// JSON Schema object for the keys an input document accepts on the
    /// command at `path`, or `None` when `path` names no subcommand (including
    /// Clap's generated `help` subcommand).
    ///
    /// Pass `&[]` for the root command. Each property records `x-ctl-flag`
    /// (`--<long>`) or `x-ctl-positional` (0-based rank), and the schema
    /// lists argument conflicts under `x-ctl-conflicts` and required groups
    /// under `x-ctl-one-of`.
    ///
    /// ```
    /// use ctl_core::prelude::*;
    ///
    /// #[derive(Parser)]
    /// #[command(version, about = "toy")]
    /// struct Cli {
    ///     #[command(flatten)]
    ///     output: OutputArgs,
    ///     #[command(subcommand)]
    ///     command: Command,
    /// }
    ///
    /// #[derive(Subcommand)]
    /// enum Command {
    ///     /// Add an item.
    ///     Add {
    ///         #[arg(long)]
    ///         title: String,
    ///     },
    /// }
    ///
    /// let schema = App::<Cli>::new("toy").input_schema(&["add"]).unwrap();
    /// assert_eq!(schema["type"], "object");
    /// assert_eq!(schema["properties"]["title"]["type"], "string");
    /// assert_eq!(schema["properties"]["title"]["x-ctl-flag"], "--title");
    /// assert_eq!(schema["required"], serde_json::json!(["title"]));
    /// ```
    #[cfg(feature = "input-document")]
    #[must_use]
    pub fn input_schema(&self, path: &[&str]) -> Option<serde_json::Value> {
        if !self.input {
            return None;
        }
        let command = self.formats.augment(C::command());
        let command = self.with_input_flags(command);
        let reserved: Vec<&str> = self.formats.shorthands().map(|(long, _)| long).collect();
        schema::input_schema(&command, path, &reserved)
    }

    /// Run against the process argv and return the exit code for `main`.
    ///
    /// The handler `execute` gets the parsed CLI. An `Err` from it is written
    /// to stderr as an error (`bin: message`, or a JSON envelope). The message
    /// is its outermost error, and the rest of the `anyhow` chain is the
    /// envelope's `causes`; an input's problems are its `problems`. It exits 1,
    /// or with the exit code of the first [`CommandError`] in the chain, whose
    /// `kind` value the envelope carries.
    ///
    /// # Panics
    ///
    /// Panics when the command disables `-h/--help` or `-V/--version`.
    /// With `input-document` it also panics when the command declares an
    /// argument with the id `input` or `input_format`, or the long name
    /// `input` or `input-format`, at any level.
    /// Rename the flag, or call `App::without_input`.
    #[must_use = "return it from main, or the command exits 0"]
    pub fn run<T>(self, execute: impl FnOnce(C) -> Result<T>) -> ExitCode
    where
        T: Respond,
    {
        self.run_from(env::args_os(), execute)
    }

    /// Run against explicit argv. The first item is the binary name.
    ///
    /// The result is the same as [`Self::run`]. Use it in tests with a fixed
    /// argv.
    ///
    /// # Panics
    ///
    /// Panics when the command disables `-h/--help` or `-V/--version`.
    /// With `input-document` it also panics when the command declares an
    /// argument with the id `input` or `input_format`, or the long name
    /// `input` or `input-format`, at any level.
    /// Rename the flag, or call `App::without_input`.
    #[must_use = "return it from main, or the command exits 0"]
    pub fn run_from<T>(
        self,
        args: impl IntoIterator<Item = impl Into<OsString>>,
        execute: impl FnOnce(C) -> Result<T>,
    ) -> ExitCode
    where
        T: Respond,
    {
        let raw = args.into_iter().map(Into::into).collect::<Vec<_>>();
        let words = raw
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        #[cfg(not(feature = "input-document"))]
        let command = self.formats.augment(C::command());
        #[cfg(feature = "input-document")]
        let command = {
            let command = self.formats.augment(C::command());
            self.with_input_flags(command)
        };
        let mut visible = command.clone();
        catalog_support::apply_cli_visibility(&mut visible, &self.command_meta);

        if let Some(code) = self.try_builtin_dispatch(&command, &visible, &raw, &words) {
            return code;
        }
        let command = visible;

        let parsed = parser::parsed_output(command.clone(), &raw);
        let named = parsed.matches.as_ref().and_then(|matches| {
            requested_format(&command, matches, &self.formats).unwrap_or(Some(FormatName::JSON))
        });
        let streamed = parsed
            .matches
            .as_ref()
            .is_some_and(|matches| matches!(matches.try_get_one::<bool>("stream"), Ok(Some(true))));
        let raw_request = View::requested(named, parsed.color).stream(streamed);
        let raw_view = self.configured_view(
            self.resolve(&raw_request)
                .unwrap_or_else(|_| View::new(&PRETTY, parsed.color)),
        );
        for warning in raw_view.env_warnings(render::process_env) {
            let _ = writeln!(io::stderr().lock(), "{}: warning: {warning}", self.bin);
        }
        let resolved = self.try_emit_help(&command, &words, &raw_view).map_or_else(
            || {
                let error_view = self.parse_error_view(&raw, &raw_request, parsed.color);
                let (cli, view) =
                    self.resolve_cli(&command, &raw, &words, &error_view, parsed.matches.as_ref())?;
                let view = self.resolve(&view).map_err(|error| {
                    let message = error.to_string();
                    let body =
                        ErrorBody::new(self.bin.as_str(), message.clone()).with_text(message);
                    self.write_app_error(&raw_view, &body, ExitCode::FAILURE)
                })?;
                Ok((cli, view))
            },
            Err,
        );
        match resolved {
            Err(code) => code,
            Ok((cli, view)) => match execute(cli) {
                Ok(value) => {
                    let code = ExitCode::from(value.reply_exit_code());
                    match value.deliver(&view) {
                        Ok(None) => self.written(Ok(()), code),
                        Ok(Some(error)) => self.failed(&view, &error),
                        Err(error) => self.written(Err(error), code),
                    }
                }
                Err(error) => self.failed(&view, &error),
            },
        }
    }

    fn try_emit_help(
        &self,
        command: &Command,
        words: &[String],
        raw_view: &View,
    ) -> Option<ExitCode> {
        let agent_help = self.resolved_agent_help(command);
        let examples_lookup = |path: &[String]| self.help_examples_for(path);
        let help_extras = HelpExtras {
            groups: &self.command_groups,
            examples: Some(&examples_lookup),
            agent_help: agent_help.as_ref(),
        };
        if words.len() == 1 && parser::requires_input(command) {
            return Some(self.written(
                help::emit_bare_grouped(command.clone(), &raw_view.render_options(), &help_extras),
                ExitCode::from(2),
            ));
        }
        match help::try_emit_grouped(command, words, &raw_view.render_options(), &help_extras) {
            Ok(true) => Some(ExitCode::SUCCESS),
            Ok(false) => None,
            Err(error) => Some(self.written(Err(error), ExitCode::SUCCESS)),
        }
    }

    fn resolve_cli(
        &self,
        command: &Command,
        raw: &[OsString],
        words: &[String],
        error_view: &View,
        selected: Option<&ArgMatches>,
    ) -> Result<(C, View), ExitCode> {
        let matches = self.matched(command, raw, words, error_view, selected)?;
        let requested = requested_format(command, &matches, &self.formats)
            .map_err(|error| self.clap_error(&error, error_view, words, command, selected))?;
        let cli = C::from_arg_matches(&matches)
            .map_err(|error| self.clap_error(&error, error_view, words, command, selected))?;
        let view = self.configured_view((self.select_view)(&cli).with_request(requested));
        if view.is_stream()
            && view.names_no_format()
            && self.formats.get(self.formats.stream_name()).is_none()
        {
            let error =
                unknown_stream_default(self.formats.stream_name(), &mut self.formats.names())
                    .format(&mut command.clone());
            return Err(self.clap_error(&error, error_view, words, command, selected));
        }
        Ok((cli, view))
    }

    fn try_builtin_dispatch(
        &self,
        command: &Command,
        visible: &Command,
        raw: &[OsString],
        words: &[String],
    ) -> Option<ExitCode> {
        #[cfg(not(any(
            feature = "usage",
            feature = "describe",
            feature = "skill",
            feature = "man"
        )))]
        let _ = (command, words);

        #[cfg(feature = "usage")]
        let code = self
            .try_run_usage(command, words)
            .or_else(|| self.before_parse.iter().find_map(|hook| hook(raw, visible)));
        #[cfg(not(feature = "usage"))]
        let code = self.before_parse.iter().find_map(|hook| hook(raw, visible));

        #[cfg(feature = "describe")]
        let code = code.or_else(|| catalog_support::try_run_describe(self, command, raw, words));

        #[cfg(feature = "skill")]
        let code = code.or_else(|| catalog_support::try_run_skill(self, command, raw, words));

        #[cfg(feature = "man")]
        let code = code.or_else(|| catalog_support::try_run_man(self, command, raw, words));

        code
    }

    #[cfg(feature = "usage")]
    fn try_run_usage(&self, command: &Command, words: &[String]) -> Option<ExitCode> {
        let task = self.mounted_as.as_ref()?;
        let spec_bin = usage::spec_bin(words.iter().skip(1), task)?;
        let mut command = command.clone();
        if !self.command_meta.is_empty() {
            catalog_support::apply_usage_visibility(&mut command, &self.command_meta);
        }
        command.set_bin_name(&spec_bin);
        let spec = (self.render_usage)(command, &spec_bin);
        Some(self.written(view::write_stdout(spec.as_bytes()), ExitCode::SUCCESS))
    }

    /// Parse `raw` against `command` with the variables under the command
    /// line and, when `--input` names a document, the document's tokens in
    /// it. A failure has been reported already, and its code is the error.
    fn matched(
        &self,
        command: &Command,
        raw: &[OsString],
        words: &[String],
        error_view: &View,
        selected: Option<&ArgMatches>,
    ) -> Result<ArgMatches, ExitCode> {
        let parse = flags::env_under_flags(parser::apply_defaults(command.clone()), raw)
            .map_err(|error| self.clap_error(&error, error_view, words, command, selected))?;
        #[cfg(feature = "input-document")]
        let document = self.joined_document(&parse, raw).map_err(|refused| {
            self.document_error(error_body::refused_document(&self.bin, refused), error_view)
        })?;
        #[cfg(feature = "input-document")]
        let tokens = document.as_ref().map_or(raw, |joined| joined.argv());
        #[cfg(not(feature = "input-document"))]
        let tokens = raw;
        parse.try_get_matches_from(tokens).map_err(|error| {
            #[cfg(feature = "input-document")]
            if let Some(refused) = document.as_ref().and_then(|joined| joined.blame(&error)) {
                let body = error_body::refused_input(&self.bin, refused, &error, command, selected);
                return self.document_error(body, error_view);
            }
            self.clap_error(&error, error_view, words, command, selected)
        })
    }

    /// `command` with `--input` and `--input-format`, unless the CLI called
    /// [`Self::without_input`]. They read `<PREFIX>_INPUT` and
    /// `<PREFIX>_INPUT_FORMAT` under the prefix `--format` reads its variable
    /// with.
    ///
    /// # Panics
    ///
    /// Panics when the command already declares a flag of either name.
    #[cfg(feature = "input-document")]
    pub(super) fn with_input_flags(&self, command: Command) -> Command {
        if !self.input {
            return command;
        }
        assert!(
            !document::clashes(&command),
            "the command declares `input` or `input-format`, which App adds to every command; rename that flag, or call App::without_input"
        );
        let prefix = format_prefix(&command);
        document::add_flags(command, prefix.as_deref())
    }

    /// The document `--input` names, joined into `raw`, or `None` when
    /// the run names none or the CLI removed the flags.
    #[cfg(feature = "input-document")]
    fn joined_document(
        &self,
        parse: &Command,
        raw: &[OsString],
    ) -> Result<Option<document::Joined>, InputError> {
        if !self.input {
            return Ok(None);
        }
        let reserved = self
            .formats
            .shorthands()
            .map(|(long, _)| long)
            .collect::<Vec<_>>();
        document::join(parse, raw, self.input_conflicts, &reserved)
    }

    /// Report a refused document as a usage error: exit code 2, in the error
    /// form of `view`, so a machine format carries no ANSI.
    #[cfg(feature = "input-document")]
    fn document_error(&self, body: ErrorBody, view: &View) -> ExitCode {
        self.write_app_error(view, &body.code(USAGE_KIND), ExitCode::from(2))
    }

    /// Write `error` to stderr in `view`'s error form and return its exit
    /// code: 1, or the code of the first [`CommandError`] in its chain, whose
    /// `kind` value the JSON envelope carries. A handler error and the error
    /// of a stream of records both end here.
    pub(super) fn failed(&self, view: &View, error: &anyhow::Error) -> ExitCode {
        #[cfg(feature = "diagnostics")]
        if let Some(diagnostic) = self.extract_diagnostic(error) {
            let formatted = self.diagnostic_formatter.format(diagnostic);
            let exit = ExitCode::from(formatted.exit_code().get());
            let plain = formatted.title().plain_text();
            let body = formatted
                .to_error_body(&self.bin)
                .with_text(plain)
                .with_diagnostic(formatted, self.diagnostic_config);
            return self.write_app_error(view, &body, exit);
        }
        let mut body = error_body::handler_error(&self.bin, error);
        let mut code = ExitCode::FAILURE;
        if let Some(failure) = CommandError::find(error) {
            code = ExitCode::from(failure.exit_status().get());
            if let Some(error_code) = failure.code_name() {
                body = body.code(error_code);
            }
        }
        self.write_app_error(view, &body, code)
    }

    #[cfg(feature = "diagnostics")]
    fn extract_diagnostic(&self, error: &anyhow::Error) -> Option<Diagnostic> {
        let direct = Diagnostic::find(error)
            .cloned()
            .or_else(|| {
                error
                    .chain()
                    .find_map(|cause| cause.downcast_ref::<DiagnosticError>())
                    .map(|wrapped| wrapped.diagnostic().clone())
            })
            .map(|diagnostic| match CommandError::find(error) {
                Some(failure) => diagnostic.with_exit_code(failure.exit_status()),
                None => diagnostic,
            });
        #[cfg(any(
            feature = "input-yaml",
            feature = "input-json",
            feature = "input-jsonc",
            feature = "input-toml"
        ))]
        let direct = direct.or_else(|| extract_input_diagnostic(error, &self.secret_fields));
        direct
    }

    /// Write `body` to stderr through `view`, emit a GitHub Actions
    /// `::error::` annotation when `GITHUB_ACTIONS=true` and `view` is not
    /// machine-readable, and return `code`.
    fn write_app_error(&self, view: &View, body: &ErrorBody, code: ExitCode) -> ExitCode {
        let written = view.write_error(body);
        github_actions::maybe_emit_error_annotation(body, view);
        self.written(written, code)
    }

    /// `view` with its format settled against this CLI's registry and the
    /// terminal check on stdout.
    pub(super) fn resolve(&self, view: &View) -> io::Result<View> {
        (*view).resolve(&self.formats, io::stdout().is_terminal())
    }

    /// Report a parse error, or print the help or version Clap stopped for.
    /// Help always comes from ctl-core's renderer, so it needs none of Clap's
    /// `help` or `color` features. `command` is the one `App` augmented with
    /// the registered formats. `selected` is the lenient read of the
    /// arguments, which picks the command whose usage line the error carries.
    pub(super) fn clap_error(
        &self,
        error: &clap::Error,
        view: &View,
        args: &[String],
        command: &Command,
        selected: Option<&ArgMatches>,
    ) -> ExitCode {
        let code = exit_code(error.exit_code());
        let kind = error.kind();
        let agent_help = self.resolved_agent_help(command);
        let examples_lookup = |path: &[String]| self.help_examples_for(path);
        let help_extras = HelpExtras {
            groups: &self.command_groups,
            examples: Some(&examples_lookup),
            agent_help: agent_help.as_ref(),
        };
        if !is_clap_display(kind) {
            let mut body = error_body::parse_error(&self.bin, error, command, selected);
            if self.auto_suggestions == AutoSuggestions::Enabled {
                let builtins = self.active_builtins(command);
                body =
                    similarity::attach_similarity(error, command, selected, args, &builtins, body);
            }
            let mut body = suggest::attach_missing(
                &self.missing_suggesters,
                &self.bin,
                error,
                command,
                selected,
                body,
            );
            if error.exit_code() == 2 {
                body = body.code(USAGE_KIND);
            }
            let status = self.write_app_error(view, &body, code);
            if error.exit_code() == 2
                && !view.is_machine_error()
                && self
                    .agent_mode
                    .resolved_active(format_prefix(command).as_deref())
            {
                let _ = writeln!(io::stderr().lock());
                let stderr_extras = HelpExtras {
                    groups: &self.command_groups,
                    examples: None,
                    agent_help: None,
                };
                let _ = help::emit_selected_to_stderr(
                    command,
                    args,
                    &view.render_options(),
                    &stderr_extras,
                );
            }
            return status;
        }
        let options = view.render_options();
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "clap::error::ErrorKind is non-exhaustive and only DisplayVersion and DisplayHelp write to stdout"
        )]
        let written = match kind {
            ErrorKind::DisplayVersion => view::write_stdout(error.to_string().as_bytes()),
            ErrorKind::DisplayHelp => help::emit_selected(command, args, &options, &help_extras),
            _ => help::emit_selected_to_stderr(command, args, &options, &help_extras),
        };
        self.written(written, code)
    }

    /// Build the projected `Examples` section for `--help` on `path` (empty for
    /// the root command), or `None` when disabled or no examples are declared.
    fn help_examples_for(&self, path: &[String]) -> Option<Section> {
        if self.help_examples == HelpExamples::Disabled {
            return None;
        }
        #[cfg(feature = "skill")]
        let layout = self.skill_doc.configured_examples_layout();
        #[cfg(not(feature = "skill"))]
        let layout = ExamplesLayout::Auto;

        let mut collected: Vec<&CommandExample> = Vec::new();
        if path.is_empty() {
            #[cfg(feature = "skill")]
            collected.extend(self.skill_doc.configured_examples());
            for meta in &self.command_meta {
                if meta.path().is_empty() {
                    collected.extend(meta.examples());
                }
            }
        } else {
            for meta in &self.command_meta {
                if meta.path() == path {
                    collected.extend(meta.examples());
                }
            }
        }
        examples_section(&collected, layout)
    }

    /// Resolve the dedicated [`AgentHelp`] footer for root help, honouring
    /// explicit overrides, opt-outs, and the default when built-in `skill` is
    /// active.
    pub(super) fn resolved_agent_help(&self, command: &Command) -> Option<AgentHelp> {
        #[cfg(not(feature = "skill"))]
        let _ = command;
        match &self.agent_help {
            AgentHelpSetting::Custom(footer) => Some(footer.clone()),
            AgentHelpSetting::Disabled => None,
            AgentHelpSetting::Auto => {
                #[cfg(feature = "skill")]
                {
                    let skill_active = self.skill_enabled.is_enabled()
                        && command.find_subcommand("skill").is_none();
                    if !skill_active {
                        return None;
                    }
                    #[cfg(feature = "describe")]
                    if self.describe_enabled.is_enabled()
                        && command.find_subcommand("describe").is_none()
                    {
                        return Some(AgentHelp::for_bin_with_describe(&self.bin));
                    }
                    Some(AgentHelp::for_bin(&self.bin))
                }
                #[cfg(not(feature = "skill"))]
                {
                    None
                }
            }
        }
    }

    /// Active built-in framework verbs that are enabled and not shadowed by a
    /// CLI-declared subcommand, used for root subcommand typo suggestions.
    pub(super) fn active_builtins(&self, command: &Command) -> Vec<&'static str> {
        #[cfg(not(any(
            feature = "describe",
            feature = "skill",
            feature = "man",
            feature = "mcp-unixd"
        )))]
        {
            let _ = command;
            Vec::new()
        }
        #[cfg(any(
            feature = "describe",
            feature = "skill",
            feature = "man",
            feature = "mcp-unixd"
        ))]
        {
            let mut builtins = Vec::new();
            #[cfg(feature = "describe")]
            if self.describe_enabled.is_enabled() && command.find_subcommand("describe").is_none() {
                builtins.push("describe");
            }
            #[cfg(feature = "skill")]
            if self.skill_enabled.is_enabled() && command.find_subcommand("skill").is_none() {
                builtins.push("skill");
            }
            #[cfg(feature = "man")]
            if self.man_enabled.is_enabled() && command.find_subcommand("man").is_none() {
                builtins.push("man");
            }
            #[cfg(feature = "mcp-unixd")]
            if self.mcp.builtin_enabled.is_enabled() && command.find_subcommand("mcp").is_none() {
                builtins.push("mcp");
            }
            builtins
        }
    }

    /// The view for a parse error.
    ///
    /// Clap's lenient read stops at the bad argument. A `--format json` after
    /// it goes unseen. The error would then print as text, coloured when
    /// `CLICOLOR_FORCE` or `FORCE_COLOR` is set, to a caller that asked for a
    /// machine format and pipes it to `jq`.
    ///
    /// So the shorthand of a registered format, `--json`, or a long
    /// `--format <name>` or `--format=<name>` that names a registered format,
    /// before `--` picks that format's error form, and a machine format never
    /// carries ANSI. Among `--format` values the last one Clap accepts wins in
    /// either direction, as it does in a full parse, so a later
    /// `--format pretty` undoes an earlier `--format json`. A shorthand asks
    /// for its format wherever it stands.
    ///
    /// The short `-f` is left out, because a CLI may bind it to another
    /// flag. The scan is lexical, so a domain option whose value happens to be
    /// `--format=json` also gets a JSON error. That only changes how a failed
    /// parse is reported.
    ///
    /// A `--stream` after the bad argument goes unseen the same way, and would
    /// leave the error in the piped default. So the scan finds it too, and when
    /// no format is named, the view is `request` resolved under `--stream`, in
    /// the stream default's error form. `request` is the view the lenient read
    /// built, before it settled a format. When the scan finds nothing,
    /// `request` resolves as it did.
    pub(super) fn parse_error_view(
        &self,
        raw: &[OsString],
        request: &View,
        color: ColorMode,
    ) -> View {
        let (last, saw_stream) = format_select::scan_parse_error_format(&self.formats, raw);
        let streamed = request.is_stream() || saw_stream;
        let Some(format) = last.and_then(|name| self.formats.get(name)) else {
            return self.configured_view(
                self.resolve(&(*request).stream(streamed))
                    .unwrap_or_else(|_| View::new(&PRETTY, color)),
            );
        };
        let color = if format.machine() { ColorMode::Never } else { color };
        self.configured_view(View::new(format, color))
    }
}

#[cfg(all(
    feature = "diagnostics",
    any(
        feature = "input-yaml",
        feature = "input-json",
        feature = "input-jsonc",
        feature = "input-toml"
    )
))]
fn extract_input_diagnostic(
    error: &anyhow::Error,
    secret_fields: &SecretFieldMatcher,
) -> Option<Diagnostic> {
    let refused = error
        .chain()
        .find_map(|cause| cause.downcast_ref::<InputError>())
        .filter(|refused| refused.source_excerpt().is_some())?;
    let mut diagnostic = Diagnostic::from_input_error(refused, secret_fields);
    if let Some(failure) = CommandError::find(error) {
        diagnostic = diagnostic.with_exit_code(failure.exit_status());
        if let Some(code) = failure.code_name() {
            diagnostic = diagnostic.with_code(code.to_owned());
        }
    }
    Some(diagnostic)
}
