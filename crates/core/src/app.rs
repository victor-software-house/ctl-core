//! The typed CLI lifecycle: [`App`] parses argv, runs a handler, and writes the
//! result through a [`View`].
//!
//! [`App::run`] reads the process argv and returns the [`ExitCode`] for `main`.
//! [`App::run_from`] takes explicit argv, which tests use. In order, a run:
//!
//! 1. answers a `--usage-spec` request from mise, then every
//!    [`App::before_parse`] hook;
//! 2. warns on stderr about an unusable style or layout variable;
//! 3. prints help, or the bare-command help, when the arguments ask for it;
//! 4. parses the arguments, with environment variables yielding to flags;
//! 5. calls the handler and writes its result, or its error, through the view.
//!
//! A failure goes to stderr in each format's own error form, so stdout
//! holds nothing after a failed run. That covers a handler error, a parse
//! error, and a result whose
//! [`Present::outcome`](crate::view::Present::outcome) is an error.
//!
//! A handler returns a [`Present`](crate::view::Present) value, or a
//! [`Reply`](crate::view::Reply) that is a value or a stream of
//! [`Records`](crate::view::Records), and prints nothing. Help, errors, and
//! results share one renderer, one theme, and one width policy. A stream of
//! records is written as it is produced under `--stream`; see
//! [`Records`](crate::view::Records).
//!
//! # Exit codes
//!
//! - A result exits with its
//!   [`Present::exit_code`](crate::view::Present::exit_code), 0 by default.
//!   Records exit 0.
//! - A handler error, or an error from the iterator of a stream of records,
//!   exits 1, or with the code of the [`CommandError`] in its chain. A JSON
//!   envelope carries that error's `kind` value.
//! - A parse error exits with Clap's code, 2 for a usage error, and its JSON
//!   envelope sets `kind` to `usage`.
//! - A bare invocation of a command that needs a subcommand or an argument
//!   prints the root help to stderr and exits 2.
//! - A reader that closed the output stream changes the code only under
//!   [`BrokenPipe::Fail`].

use std::{
    ffi::OsString,
    fmt,
    io::{self, ErrorKind},
    marker::PhantomData,
    process::ExitCode,
};

use clap::Command;
#[cfg(feature = "completion")]
use clap::CommandFactory;

#[cfg(feature = "skill")]
use crate::catalog::skill::SkillDoc;
#[cfg(feature = "completion")]
use crate::completion;
#[cfg(feature = "diagnostics")]
use crate::diagnostic::{
    DefaultDiagnosticFormatter, DiagnosticFormatter, DiagnosticRenderConfig, SecretFieldMatcher,
};
#[cfg(feature = "usage")]
use crate::usage;
use crate::{
    catalog::CommandMeta,
    color::ColorMode,
    format::Formats,
    help::{AgentHelp, CommandGroup, HelpExamples},
    render::RenderOptions,
    theme::Theme,
    view::{JsonLayout, View},
};

pub mod catalog;
#[cfg(feature = "input-document")]
pub(crate) mod document;
pub(crate) mod error_body;
mod format_select;
#[cfg(any(
    feature = "input-toml",
    feature = "input-yaml",
    feature = "input-jsonc",
    feature = "input-json"
))]
mod input;
#[cfg(feature = "mcp")]
pub mod mcp;
mod run;
pub(crate) mod schema;

#[cfg(feature = "mcp")]
use catalog::support::AppMcpState;
#[cfg(any(feature = "describe", feature = "skill", feature = "man"))]
use catalog::support::BuiltinVerb;
pub use ctl_agents::{self as agent, AgentMode};
#[cfg(feature = "input-document")]
pub use document::InputConflicts;
use error_body::suggest::MissingArgSuggesters;
pub use error_body::{command_error::CommandError, suggest::MissingArgContext};
#[cfg(any(feature = "describe", feature = "mcp-unixd"))]
use format_select::requested_format;

/// Whether automatic zero-dependency typo suggestions are attached to parse
/// errors.
#[derive(Clone, Copy, Eq, PartialEq)]
enum AutoSuggestions {
    Enabled,
    Disabled,
}

/// How [`App`] chooses the dedicated `Agent` footer in root help.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
enum AgentHelpSetting {
    /// Emit the default agent footer when built-in `skill` is active.
    #[default]
    Auto,
    /// Always emit this explicit footer.
    Custom(AgentHelp),
    /// Never emit an agent footer.
    Disabled,
}

type BeforeParse = Box<dyn Fn(&[OsString], &Command) -> Option<ExitCode>>;
type SelectView<C> = Box<dyn Fn(&C) -> View>;
#[cfg(feature = "usage")]
type RenderUsage = Box<dyn Fn(Command, &str) -> String>;

/// A fallback width the CLI chose, including `None` to disable it.
#[derive(Clone, Copy)]
struct Fallback(Option<u16>);

/// How [`App`] exits when the reader closes stdout or stderr before the
/// output is written, as `head -1` does.
///
/// A closed pipe never turns a failure into success, and never hides a more
/// specific code. A command that failed, or a parse error, keeps its own exit
/// code under either policy. A script never reads a failed run as a passing
/// one because its reader went away. A check such as `$? -eq 2` behaves the
/// same under both.
///
/// A CLI built on ctl-core ignores SIGPIPE, as every Rust program does by
/// default. A closed pipe then reaches it as a failed write, not as a signal.
///
/// The set is closed, and the enum is not `#[non_exhaustive]`. A run that
/// failed keeps its code under either policy. So a policy decides only
/// whether a successful run whose reader left still exits 0.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum BrokenPipe {
    /// Exit with the code the command would have exited with had every byte
    /// been read, and write nothing to stderr. A command that succeeded
    /// exits 0: the reader had what it wanted, and a script under
    /// `set -o pipefail` keeps going.
    #[default]
    Ignore,
    /// Exit 1 when the command succeeded, for a CLI that treats a reader that
    /// stopped early as an error. A command that
    /// already failed keeps its own code.
    Fail,
}

/// One ctl process: short-circuits, help, parsing, execution, and presentation.
///
/// `C` is the CLI's Clap parser. Build an `App` with [`Self::new`],
/// configure it with the builder methods, and finish with [`Self::run`].
/// Every builder takes `self`, so a setting set later replaces an earlier one.
/// The one exception: [`Self::theme`] wins over the theme in [`Self::styles`],
/// whichever is called first.
pub struct App<C> {
    bin: String,
    before_parse: Vec<BeforeParse>,
    select_view: SelectView<C>,
    formats: Formats,
    automatic_width_buffer: Option<u16>,
    automatic_width_buffer_envs: Option<&'static [&'static str]>,
    minimum_automatic_width: Option<u16>,
    fallback_width: Option<Fallback>,
    styles: Option<RenderOptions>,
    json_layout: Option<JsonLayout>,
    json_layout_envs: Option<&'static [&'static str]>,
    theme: Option<Theme>,
    broken_pipe: BrokenPipe,
    command_groups: Vec<CommandGroup>,
    command_meta: Vec<CommandMeta>,
    agent_mode: AgentMode,
    agent_help: AgentHelpSetting,
    help_examples: HelpExamples,
    auto_suggestions: AutoSuggestions,
    #[cfg(feature = "describe")]
    describe_enabled: BuiltinVerb,
    #[cfg(feature = "skill")]
    skill_enabled: BuiltinVerb,
    #[cfg(feature = "skill")]
    skill_doc: SkillDoc,
    #[cfg(feature = "man")]
    man_enabled: BuiltinVerb,
    #[cfg(feature = "mcp")]
    mcp: AppMcpState,
    #[cfg(feature = "input-document")]
    input: bool,
    #[cfg(feature = "input-document")]
    input_conflicts: InputConflicts,
    #[cfg(feature = "usage")]
    mounted_as: Option<String>,
    #[cfg(feature = "usage")]
    render_usage: RenderUsage,
    #[cfg(feature = "diagnostics")]
    diagnostic_formatter: Box<dyn DiagnosticFormatter>,
    #[cfg(feature = "diagnostics")]
    diagnostic_config: DiagnosticRenderConfig,
    #[cfg(feature = "diagnostics")]
    secret_fields: SecretFieldMatcher,
    missing_suggesters: MissingArgSuggesters,
    marker: PhantomData<C>,
}

/// Names the binary only: the hooks are closures, which have no `Debug`.
impl<C> fmt::Debug for App<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("App")
            .field("bin", &self.bin)
            .finish_non_exhaustive()
    }
}

impl<C> App<C> {
    /// Build a CLI named `bin` with the built-in formats and automatic colour.
    ///
    /// `bin` prefixes error lines (`bin: message`) and names the binary in
    /// JSON error envelopes. The default view requests no format, so a run
    /// writes the format `--format`, a shorthand such as `--json`, or its
    /// variable names, and otherwise the default of [`Self::formats`].
    /// [`Self::view`] replaces the default view.
    #[must_use]
    pub fn new(bin: impl Into<String>) -> Self {
        Self {
            bin: bin.into(),
            before_parse: Vec::new(),
            select_view: Box::new(|_| View::requested(None, ColorMode::Auto)),
            formats: Formats::builtin(),
            automatic_width_buffer: None,
            automatic_width_buffer_envs: None,
            minimum_automatic_width: None,
            fallback_width: None,
            styles: None,
            json_layout: None,
            json_layout_envs: None,
            theme: None,
            broken_pipe: BrokenPipe::Ignore,
            command_groups: Vec::new(),
            command_meta: Vec::new(),
            agent_mode: AgentMode::Auto,
            agent_help: AgentHelpSetting::Auto,
            help_examples: HelpExamples::LongOnly,
            auto_suggestions: AutoSuggestions::Enabled,
            #[cfg(feature = "describe")]
            describe_enabled: BuiltinVerb::Enabled,
            #[cfg(feature = "skill")]
            skill_enabled: BuiltinVerb::Enabled,
            #[cfg(feature = "skill")]
            skill_doc: SkillDoc::new(),
            #[cfg(feature = "man")]
            man_enabled: BuiltinVerb::Enabled,
            #[cfg(feature = "mcp")]
            mcp: AppMcpState::new(),
            #[cfg(feature = "input-document")]
            input: true,
            #[cfg(feature = "input-document")]
            input_conflicts: InputConflicts::Drop,
            #[cfg(feature = "usage")]
            mounted_as: None,
            #[cfg(feature = "usage")]
            render_usage: Box::new(usage::spec),
            #[cfg(feature = "diagnostics")]
            diagnostic_formatter: Box::new(DefaultDiagnosticFormatter),
            #[cfg(feature = "diagnostics")]
            diagnostic_config: DiagnosticRenderConfig::new(),
            #[cfg(feature = "diagnostics")]
            secret_fields: SecretFieldMatcher::default(),
            missing_suggesters: MissingArgSuggesters::default(),
            marker: PhantomData,
        }
    }

    /// Pick the [`View`] for a run from the parsed CLI, usually from
    /// [`OutputArgs`](crate::OutputArgs).
    ///
    /// The `select` closure runs after a successful parse. Help and parse
    /// errors come before it, so they read the format and colour from the raw
    /// arguments instead. The width, style, and layout settings of this `App`
    /// are applied on top of the view `select` returns.
    ///
    /// A view that only requests a format, as
    /// [`OutputArgs::view`](crate::OutputArgs::view) returns, takes the format
    /// `App` reads from `--format`, every registered shorthand, and their
    /// variables, and then the default for the terminal check. A view that
    /// names a registered format, as [`View::new`] builds, keeps it.
    #[must_use]
    pub fn view(mut self, select: impl Fn(&C) -> View + 'static) -> Self {
        self.select_view = Box::new(select);
        self
    }

    /// Install the formats this CLI offers, in place of
    /// [`Formats::builtin`]. `--format`'s help, completion, the Usage spec, and
    /// parse errors list exactly the registered names, each shorthand becomes
    /// a flag, and the registry's defaults apply when no format is named.
    #[must_use]
    pub fn formats(mut self, formats: Formats) -> Self {
        self.formats = formats;
        self
    }

    /// Override the number of cells subtracted from an automatically
    /// detected width, for help, errors, and command output. Zero disables the
    /// subtraction. An explicit view width stays exact.
    #[must_use]
    pub fn automatic_width_buffer(mut self, cells: u16) -> Self {
        self.automatic_width_buffer = Some(cells);
        self
    }

    /// Replace the ordered environment names that set the buffer, for every
    /// automatic-width render. An empty slice disables environment lookup.
    #[must_use]
    pub fn automatic_width_buffer_envs(mut self, names: &'static [&'static str]) -> Self {
        self.automatic_width_buffer_envs = Some(names);
        self
    }

    /// Set the floor, in cells, for an automatically detected width.
    #[must_use]
    pub fn minimum_automatic_width(mut self, cells: u16) -> Self {
        self.minimum_automatic_width = Some(cells);
        self
    }

    /// Lay out to `width` cells when no width is detected. `None` turns the
    /// fallback off, so tables render at their natural width.
    #[must_use]
    pub fn fallback_width(mut self, width: Option<u16>) -> Self {
        self.fallback_width = Some(Fallback(width));
        self
    }

    /// Take `--input <FILE>` and `--input-format <NAME>` off every command.
    ///
    /// Without this call, `App` adds both to the root command as global flags,
    /// under an "Input" heading.
    /// A command is then filled from a document: a TOML, YAML, JSONC or JSON
    /// file, or stdin for `--input -`.
    /// The document's keys are the selected command's long names and positional
    /// ids, and each value goes through the argument's own parser and rules.
    /// The command line wins over the environment, the environment over the
    /// document, and the document over the default.
    /// See [`Self::input_conflicts`] for a key that loses.
    ///
    /// Call it when the CLI declares `--input` or `--input-format` itself.
    /// `run` and `run_from` panic when it does and this call is missing.
    #[cfg(feature = "input-document")]
    #[must_use]
    pub fn without_input(mut self) -> Self {
        self.input = false;
        self
    }

    /// Say what a document key does when the command line or the environment
    /// decides its argument already. The default is [`InputConflicts::Drop`].
    ///
    /// A key conflicts when the command line sets the same argument, the other
    /// side of its `--x`/`--no-x` pair, or an argument it conflicts with.
    /// A variable that stays bound does the same.
    #[cfg(feature = "input-document")]
    #[must_use]
    pub fn input_conflicts(mut self, policy: InputConflicts) -> Self {
        self.input_conflicts = policy;
        self
    }

    /// Take the theme, record style, table frame, row separation, column
    /// floor, table fit, and the variables they read from `styles`, for help,
    /// errors, and command output. Its colour and width settings are ignored.
    #[must_use]
    #[expect(
        clippy::large_types_passed_by_value,
        reason = "public signature that takes the options by value, as every RenderOptions builder does; a reference would break every caller"
    )]
    pub fn styles(mut self, styles: RenderOptions) -> Self {
        self.styles = Some(styles);
        self
    }

    /// Lay out JSON output as `layout`. This beats the environment.
    #[must_use]
    pub fn json_layout(mut self, layout: JsonLayout) -> Self {
        self.json_layout = Some(layout);
        self
    }

    /// Replace the ordered environment names read for the JSON layout.
    /// An empty slice disables lookup.
    #[must_use]
    pub fn json_layout_envs(mut self, names: &'static [&'static str]) -> Self {
        self.json_layout_envs = Some(names);
        self
    }

    /// Draw help, errors, and command output in `theme`, in place of
    /// [`Theme::default`]. It also replaces the theme a [`Self::styles`]
    /// value carries. Colour is still the colour mode's choice:
    /// `--color never` writes no style.
    #[must_use]
    pub fn theme(mut self, theme: Theme) -> Self {
        self.theme = Some(theme);
        self
    }

    /// Exit as `policy` says when the reader closes stdout or stderr before
    /// the output is written. The default, [`BrokenPipe::Ignore`], exits
    /// with the command's own code and writes nothing to stderr.
    #[must_use]
    pub fn broken_pipe(mut self, policy: BrokenPipe) -> Self {
        self.broken_pipe = policy;
        self
    }

    /// Configure whether agent environment detection appends targeted command
    /// help to stderr on non-machine exit-2 usage errors. Defaults to
    /// [`AgentMode::Auto`].
    #[must_use]
    pub const fn agent_mode(mut self, mode: AgentMode) -> Self {
        self.agent_mode = mode;
        self
    }

    /// Disable automatic agent-mode error help regardless of environment
    /// variables.
    #[must_use]
    pub const fn without_agent_mode(mut self) -> Self {
        self.agent_mode = AgentMode::Never;
        self
    }

    /// Install a dedicated [`AgentHelp`] footer section rendered apart from
    /// `Examples` on root help.
    #[must_use]
    pub fn agent_help(mut self, help: AgentHelp) -> Self {
        self.agent_help = AgentHelpSetting::Custom(help);
        self
    }

    /// Disable the dedicated [`AgentHelp`] footer even when built-in `skill`
    /// is enabled.
    #[must_use]
    pub fn without_agent_help(mut self) -> Self {
        self.agent_help = AgentHelpSetting::Disabled;
        self
    }

    /// Control whether `--help` projects structured examples from `SkillDoc`
    /// and `CommandMeta` when Clap declares no `after_help`. Defaults to
    /// [`HelpExamples::LongOnly`].
    #[must_use]
    pub const fn help_examples(mut self, policy: HelpExamples) -> Self {
        self.help_examples = policy;
        self
    }

    /// Disable automatic projection of structured examples onto `--help`.
    #[must_use]
    pub const fn without_help_examples(mut self) -> Self {
        self.help_examples = HelpExamples::Disabled;
        self
    }

    /// Disable automatic zero-dependency typo suggestions on parse errors.
    #[must_use]
    pub const fn without_suggestions(mut self) -> Self {
        self.auto_suggestions = AutoSuggestions::Disabled;
        self
    }

    /// Install a custom [`DiagnosticFormatter`] to override or localize
    /// diagnostic titles, span labels, notes, and help footers by code before
    /// terminal or JSON rendering.
    #[cfg(feature = "diagnostics")]
    #[must_use]
    pub fn diagnostic_formatter(mut self, formatter: impl DiagnosticFormatter + 'static) -> Self {
        self.diagnostic_formatter = Box::new(formatter);
        self
    }

    /// Override terminal snippet layout (full, compact, no-graphics, decor,
    /// width, and hyperlinks) for structured diagnostics.
    #[cfg(feature = "diagnostics")]
    #[must_use]
    pub const fn diagnostic_config(mut self, config: DiagnosticRenderConfig) -> Self {
        self.diagnostic_config = config;
        self
    }

    /// Replace the [`SecretFieldMatcher`] used to mask secret-tagged source
    /// spans when converting `InputError`s into diagnostics.
    #[cfg(feature = "diagnostics")]
    #[must_use]
    pub fn secret_fields(mut self, matcher: SecretFieldMatcher) -> Self {
        self.secret_fields = matcher;
        self
    }

    /// List the root's commands `commands` under `heading` in help, in that
    /// order, as Clap has no heading for a subcommand.
    ///
    /// Each call adds one group, and the groups show in the order added. The
    /// root's other visible commands follow under `Commands`, and a name that
    /// matches no visible command is skipped. Help for a subcommand shows its
    /// own commands under `Commands`.
    #[must_use]
    pub fn command_group(
        mut self,
        heading: impl Into<String>,
        commands: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        self.command_groups.push(CommandGroup {
            heading: heading.into(),
            commands: commands.into_iter().map(Into::into).collect(),
        });
        self
    }

    /// The exit code once output meant to end with `code` was written.
    /// `written` is the result of the write.
    ///
    /// `code` is the answer when the write went through, and a failure when it
    /// did not. When the reader closed the stream, [`BrokenPipe::Ignore`]
    /// keeps `code`. [`BrokenPipe::Fail`] keeps a failing `code` and turns
    /// success into a failure. Nothing is reported on stderr, which may be the
    /// stream that closed.
    fn written(&self, written: io::Result<()>, code: ExitCode) -> ExitCode {
        match written {
            Ok(()) => code,
            Err(error) if error.kind() == ErrorKind::BrokenPipe => match self.broken_pipe {
                BrokenPipe::Fail if code == ExitCode::SUCCESS => ExitCode::FAILURE,
                BrokenPipe::Ignore | BrokenPipe::Fail => code,
            },
            Err(_) => ExitCode::FAILURE,
        }
    }

    fn configured_view(&self, mut view: View) -> View {
        if let Some(buffer) = self.automatic_width_buffer {
            view = view.automatic_width_buffer(buffer);
        }
        if let Some(names) = self.automatic_width_buffer_envs {
            view = view.automatic_width_buffer_envs(names);
        }
        if let Some(minimum) = self.minimum_automatic_width {
            view = view.minimum_automatic_width(minimum);
        }
        if let Some(Fallback(width)) = self.fallback_width {
            view = view.fallback_width(width);
        }
        if let Some(styles) = self.styles {
            view = view.styles(styles);
        }
        if let Some(theme) = self.theme {
            view = view.theme(theme);
        }
        if let Some(layout) = self.json_layout {
            view = view.json_layout(layout);
        }
        if let Some(names) = self.json_layout_envs {
            view = view.json_layout_envs(names);
        }
        view
    }

    /// Add a hook that runs before parsing and may end the run.
    ///
    /// A hook gets the raw argv, program name first. Returning `Some(code)`
    /// stops the run with that code. Hooks run in the order added, after a
    /// `--usage-spec` request and before help and parsing.
    #[must_use]
    pub fn before_parse(
        mut self,
        hook: impl Fn(&[OsString]) -> Option<ExitCode> + 'static,
    ) -> Self {
        self.before_parse.push(Box::new(move |args, _| hook(args)));
        self
    }

    /// Answer `COMPLETE=<shell>` before parsing, so the script the
    /// `completion` verb prints can ask this binary for candidates.
    ///
    /// A run without the variable, or with it empty or `0`, parses as usual.
    /// See [the `completion` module](crate::completion).
    #[cfg(feature = "completion")]
    #[must_use]
    pub fn completion(mut self) -> Self
    where
        C: CommandFactory + 'static,
    {
        let bin = self.bin.clone();
        self.before_parse.push(Box::new(move |args, command| {
            completion::complete(&bin, args, command)
        }));
        self
    }

    /// Answer a `--usage-spec` request from mise for the task named `task`.
    ///
    /// When argv matches, the run prints the Usage spec to stdout and exits 0
    /// without parsing. See [the `usage` module](crate::usage) for the argv
    /// shape.
    #[cfg(feature = "usage")]
    #[must_use]
    pub fn mounted_as(mut self, task: impl Into<String>) -> Self {
        self.mounted_as = Some(task.into());
        self
    }
}

#[cfg(test)]
mod tests;
