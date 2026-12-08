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

use std::ffi::OsString;
use std::marker::PhantomData;
use std::process::ExitCode;
use std::{fmt, io};

use clap::Command;
#[cfg(feature = "completion")]
use clap::CommandFactory;

use crate::catalog::CommandMeta;
#[cfg(feature = "skill")]
use crate::catalog::skill::SkillProse;
use crate::color::ColorMode;
#[cfg(feature = "completion")]
use crate::completion;
use crate::format::Formats;
use crate::help::CommandGroup;
use crate::render::RenderOptions;
use crate::theme::Theme;
#[cfg(feature = "usage")]
use crate::usage;
use crate::view::{JsonLayout, View};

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

#[cfg(any(feature = "describe", feature = "skill", feature = "man"))]
use catalog::support::BuiltinVerb;
#[cfg(feature = "input-document")]
pub use document::InputConflicts;
pub use error_body::command_error::CommandError;
pub use error_body::suggest::MissingArgContext;
#[cfg(any(feature = "describe", feature = "mcp-unixd"))]
use format_select::requested_format;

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
    #[cfg(feature = "describe")]
    describe_enabled: BuiltinVerb,
    #[cfg(feature = "skill")]
    skill_enabled: BuiltinVerb,
    #[cfg(feature = "skill")]
    skill_prose: SkillProse,
    #[cfg(feature = "man")]
    man_enabled: BuiltinVerb,
    #[cfg(feature = "mcp")]
    mcp: catalog::support::AppMcpState,
    #[cfg(feature = "input-document")]
    input: bool,
    #[cfg(feature = "input-document")]
    input_conflicts: InputConflicts,
    #[cfg(feature = "usage")]
    mounted_as: Option<String>,
    #[cfg(feature = "usage")]
    render_usage: RenderUsage,
    missing_suggesters: error_body::suggest::MissingArgSuggesters,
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
            #[cfg(feature = "describe")]
            describe_enabled: BuiltinVerb::Enabled,
            #[cfg(feature = "skill")]
            skill_enabled: BuiltinVerb::Enabled,
            #[cfg(feature = "skill")]
            skill_prose: SkillProse::new(),
            #[cfg(feature = "man")]
            man_enabled: BuiltinVerb::Enabled,
            #[cfg(feature = "mcp")]
            mcp: catalog::support::AppMcpState::new(),
            #[cfg(feature = "input-document")]
            input: true,
            #[cfg(feature = "input-document")]
            input_conflicts: InputConflicts::Drop,
            #[cfg(feature = "usage")]
            mounted_as: None,
            #[cfg(feature = "usage")]
            render_usage: Box::new(usage::spec),
            missing_suggesters: error_body::suggest::MissingArgSuggesters::default(),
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
            Err(error) if error.kind() == io::ErrorKind::BrokenPipe => match self.broken_pipe {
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
mod tests {
    use std::cell::Cell;
    use std::ffi::OsString;
    use std::io;
    use std::process::ExitCode;
    use std::rc::Rc;

    use clap::{CommandFactory, Parser, Subcommand};
    use ctl_text::anstyle::Effects;
    use serde::Serialize;

    use super::format_select::{is_clap_display, requested_format};
    use super::{App, BrokenPipe};
    use crate::document::{Document, Fields};
    use crate::format::{FormatName, Formats, JSON, PRETTY};
    use crate::render::{RecordStyle, RenderOptions};
    use crate::view::{JsonLayout, Present, View};
    use crate::{ColorMode, OutputArgs, Role, Theme, parser};

    #[derive(Parser)]
    #[command(version, about = "toy")]
    struct Cli {
        #[command(flatten)]
        output: OutputArgs,
        #[command(subcommand)]
        command: Command,
    }

    #[derive(Subcommand)]
    enum Command {
        /// Show status.
        Status(StatusArgs),
    }

    #[derive(clap::Args)]
    struct StatusArgs {
        /// Domain text that may begin with a hyphen.
        #[arg(short = 'm', long, allow_hyphen_values = true)]
        message: Option<String>,
    }

    #[derive(Parser)]
    #[command(version, about = "optional toy")]
    struct OptionalCli {}

    #[derive(Parser)]
    #[command(version, about = "nested toy")]
    struct NestedCli {
        #[command(subcommand)]
        command: NestedCommand,
    }

    #[derive(Subcommand)]
    enum NestedCommand {
        /// Group commands.
        Group {
            #[command(subcommand)]
            command: GroupCommand,
        },
    }

    #[derive(Subcommand)]
    enum GroupCommand {
        /// Show status.
        Status,
    }

    #[derive(Serialize)]
    struct Status {
        pending: usize,
    }

    impl Present for Status {
        fn present(&self) -> Document {
            Document::new().fields(Fields::new().row("pending", self.pending.to_string()))
        }
    }

    #[test]
    fn parses_executes_and_suppresses_quiet_pretty() {
        let ran = Rc::new(Cell::new(false));
        let observed = Rc::clone(&ran);
        let code = App::<Cli>::new("toy")
            .view(|cli| {
                View::requested(cli.output.format, cli.output.color())
                    .quiet(cli.output.quiet)
                    .width(80)
            })
            .run_from(["toy", "status", "--quiet"], move |_| {
                observed.set(true);
                Ok(Status { pending: 0 })
            });
        assert_eq!(code, ExitCode::SUCCESS);
        assert!(ran.get());
    }

    #[derive(Clone, Copy)]
    enum ParseErrorFormat {
        Json,
        Pretty,
    }

    /// A bad argument before `--format json` still gets a JSON error, so
    /// machine output stays plain whatever the colour environment says.
    #[rstest::rstest]
    #[case::format_json_after_bogus(&["toy", "status", "--bogus", "--format", "json"], ParseErrorFormat::Json)]
    #[case::format_eq_json_after_bogus(&["toy", "status", "--bogus", "--format=json"], ParseErrorFormat::Json)]
    #[case::no_format_flag(&["toy", "status", "--bogus"], ParseErrorFormat::Pretty)]
    #[case::format_json_after_double_dash(&["toy", "status", "--bogus", "--", "--format", "json"], ParseErrorFormat::Pretty)]
    #[case::format_pretty_after_bogus(&["toy", "status", "--bogus", "--format", "pretty"], ParseErrorFormat::Pretty)]
    #[case::format_json_then_pretty(&["toy", "--bogus", "--format", "json", "--format", "pretty"], ParseErrorFormat::Pretty)]
    #[case::format_pretty_then_json(&["toy", "--bogus", "--format=pretty", "--format", "json"], ParseErrorFormat::Json)]
    #[case::json_shorthand_before_subcommand(&["toy", "--json", "status", "--bogus"], ParseErrorFormat::Json)]
    #[case::json_shorthand_after_bogus(&["toy", "status", "--bogus", "--json"], ParseErrorFormat::Json)]
    #[case::json_shorthand_with_format_pretty(&["toy", "--json", "--bogus", "--format", "pretty"], ParseErrorFormat::Json)]
    #[case::json_shorthand_after_double_dash(&["toy", "status", "--bogus", "--", "--json"], ParseErrorFormat::Pretty)]
    #[case::unknown_format_yaml(&["toy", "status", "--bogus", "--format", "yaml"], ParseErrorFormat::Pretty)]
    fn a_parse_error_honours_a_later_json_format(
        #[case] argv: &[&str],
        #[case] expected: ParseErrorFormat,
    ) {
        let app = App::<Cli>::new("toy");
        let pretty = View::new(&PRETTY, ColorMode::Always);
        let raw: Vec<OsString> = argv.iter().map(OsString::from).collect();
        let view = app.parse_error_view(&raw, &pretty, ColorMode::Always);
        match expected {
            ParseErrorFormat::Json => {
                assert_eq!(view.format(), FormatName::JSON, "{argv:?}");
                assert!(view.is_machine(), "{argv:?}");
                assert_eq!(
                    view.render_options(),
                    RenderOptions::new(ColorMode::Never),
                    "{argv:?}"
                );
            }
            ParseErrorFormat::Pretty => {
                assert_ne!(view.format(), FormatName::JSON, "{argv:?}");
                assert!(!view.is_machine(), "{argv:?}");
            }
        }
    }

    #[test]
    fn a_later_pretty_flag_overrides_pre_parse_json() {
        let app = App::<Cli>::new("toy");
        let json_first = View::new(&JSON, ColorMode::Never);
        let raw: Vec<OsString> = ["toy", "--format", "json", "--bogus", "--format", "pretty"]
            .iter()
            .map(OsString::from)
            .collect();
        assert_eq!(
            app.parse_error_view(&raw, &json_first, ColorMode::Always)
                .format(),
            FormatName::PRETTY,
            "a later --format pretty undoes the pre-parse's JSON"
        );
    }

    #[test]
    fn pre_parse_hook_runs_before_clap() {
        let code = App::<Cli>::new("toy")
            .before_parse(|args| {
                args.iter()
                    .any(|arg| arg == "--complete")
                    .then_some(ExitCode::SUCCESS)
            })
            .run_from(["toy", "--complete"], |_| Ok(Status { pending: 0 }));
        assert_eq!(code, ExitCode::SUCCESS);
    }

    #[cfg(feature = "usage")]
    #[test]
    fn mounted_usage_accepts_a_custom_renderer() {
        use std::cell::RefCell;

        let observed = Rc::new(RefCell::new(None));
        let callback_observed = Rc::clone(&observed);
        let code = App::<Cli>::new("toy")
            .mounted_as("q")
            .usage_spec(move |command, bin| {
                *callback_observed.borrow_mut() =
                    Some((bin.to_owned(), command.get_bin_name().map(str::to_owned)));
                format!("custom {bin}\n")
            })
            .run_from(["toy", "--usage-spec=mounted"], |_| {
                Ok(Status { pending: 0 })
            });
        assert_eq!(code, ExitCode::SUCCESS);
        assert_eq!(
            observed.borrow().as_ref(),
            Some(&("mounted".to_owned(), Some("mounted".to_owned())))
        );
    }

    #[test]
    fn app_width_policy_configures_every_view() {
        let app = App::<Cli>::new("toy")
            .automatic_width_buffer(0)
            .automatic_width_buffer_envs(&["TOY_BUFFER", "LEGACY_BUFFER"])
            .minimum_automatic_width(8);
        let view = app.configured_view(View::new(&PRETTY, ColorMode::Never));
        assert_eq!(
            view.render_options(),
            RenderOptions::new(ColorMode::Never)
                .automatic_width_buffer(0)
                .automatic_width_buffer_envs(&["TOY_BUFFER", "LEGACY_BUFFER"])
                .minimum_automatic_width(8)
        );
    }

    #[test]
    fn app_json_layout_envs_reach_every_view() {
        let compact = |name: &str| (name == "TOY_JSON").then(|| "compact".to_owned());
        let view = App::<Cli>::new("toy")
            .json_layout_envs(&["TOY_JSON"])
            .configured_view(View::new(&JSON, ColorMode::Never));
        assert_eq!(view.json_layout_with(compact), JsonLayout::Compact);
        let disabled = App::<Cli>::new("toy")
            .json_layout_envs(&[])
            .configured_view(View::new(&JSON, ColorMode::Never));
        assert_eq!(disabled.json_layout_with(compact), JsonLayout::Pretty);
    }

    #[test]
    fn app_styles_and_fallback_reach_every_view() {
        let app = App::<Cli>::new("toy")
            .fallback_width(None)
            .styles(RenderOptions::new(ColorMode::Never).record_style(RecordStyle::Boxed))
            .json_layout(JsonLayout::Compact);
        let options = app
            .configured_view(View::new(&PRETTY, ColorMode::Never))
            .render_options();
        assert_eq!(
            options,
            RenderOptions::new(ColorMode::Never)
                .fallback_width(None)
                .record_style(RecordStyle::Boxed)
        );
        assert_eq!(options.resolved_record_style(), RecordStyle::Boxed);
        let json = app
            .configured_view(View::new(&JSON, ColorMode::Never))
            .capture(&Status { pending: 1 })
            .unwrap();
        assert_eq!(json.text(), "{\"pending\":1}\n");
    }

    #[test]
    fn app_theme_reaches_every_view_over_the_styles_theme() {
        let underline = ctl_text::Style::new().effects(Effects::UNDERLINE);
        let theme = Theme::new().style(Role::Heading, underline);
        let app = App::<Cli>::new("toy")
            .theme(theme)
            .styles(RenderOptions::new(ColorMode::Never).record_style(RecordStyle::Boxed));
        let options = app
            .configured_view(View::new(&PRETTY, ColorMode::Always))
            .render_options();
        assert_eq!(
            options,
            RenderOptions::new(ColorMode::Always)
                .theme(theme)
                .record_style(RecordStyle::Boxed)
        );
        assert_eq!(options.resolved_record_style(), RecordStyle::Boxed);
    }

    #[test]
    fn a_closed_pipe_exits_as_the_policy_says() {
        let closed = || Err(io::Error::from(io::ErrorKind::BrokenPipe));
        let other = || Err(io::Error::other("disk full"));
        let ignore = App::<Cli>::new("toy");
        assert_eq!(
            ignore.written(closed(), ExitCode::SUCCESS),
            ExitCode::SUCCESS
        );
        assert_eq!(
            ignore.written(closed(), ExitCode::from(2)),
            ExitCode::from(2)
        );
        assert_eq!(
            ignore.written(closed(), ExitCode::FAILURE),
            ExitCode::FAILURE
        );
        assert_eq!(
            ignore.written(other(), ExitCode::SUCCESS),
            ExitCode::FAILURE
        );
        assert_eq!(ignore.written(Ok(()), ExitCode::from(2)), ExitCode::from(2));
        let fail = App::<Cli>::new("toy").broken_pipe(BrokenPipe::Fail);
        assert_eq!(fail.written(closed(), ExitCode::SUCCESS), ExitCode::FAILURE);
        assert_eq!(fail.written(closed(), ExitCode::from(2)), ExitCode::from(2));
        assert_eq!(fail.written(closed(), ExitCode::FAILURE), ExitCode::FAILURE);
    }

    #[test]
    fn defaults_are_pretty_auto() {
        let app = App::<Cli>::new("toy")
            .view(|_| View::new(&PRETTY, ColorMode::Auto).quiet(true).width(80));
        let code = app.run_from(["toy", "status"], |_| Ok(Status { pending: 0 }));
        assert_eq!(code, ExitCode::SUCCESS);
    }

    #[test]
    fn clap_help_kinds_stay_on_claps_display_path() {
        use clap::error::ErrorKind;

        assert!(is_clap_display(ErrorKind::DisplayVersion));
        assert!(is_clap_display(ErrorKind::DisplayHelp));
        assert!(is_clap_display(
            ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand
        ));
        assert!(!is_clap_display(ErrorKind::UnknownArgument));
    }

    #[test]
    fn missing_nested_subcommand_uses_claps_help_exit() {
        let code =
            App::<NestedCli>::new("toy").run_from(["toy", "group"], |_| Ok(Status { pending: 0 }));
        assert_eq!(code, ExitCode::from(2));
    }

    #[test]
    fn bare_invocation_is_usage_error() {
        let code = App::<Cli>::new("toy").run_from(["toy"], |_| Ok(Status { pending: 0 }));
        assert_eq!(code, ExitCode::from(2));
    }

    #[test]
    fn bare_invocation_executes_when_the_root_accepts_it() {
        let ran = Rc::new(Cell::new(false));
        let observed = Rc::clone(&ran);
        let code = App::<OptionalCli>::new("toy").run_from(["toy"], move |_| {
            observed.set(true);
            Ok(Status { pending: 0 })
        });
        assert_eq!(code, ExitCode::SUCCESS);
        assert!(ran.get());
    }

    #[test]
    fn explicit_help_used_as_a_domain_value_reaches_execution() {
        let ran = Rc::new(Cell::new(false));
        let observed = Rc::clone(&ran);
        let code = App::<Cli>::new("toy").run_from(["toy", "status", "-m", "--help"], move |_| {
            observed.set(true);
            Ok(Status { pending: 0 })
        });
        assert_eq!(code, ExitCode::SUCCESS);
        assert!(ran.get());
    }

    #[test]
    fn parsed_output_uses_clap_to_separate_globals_from_domain_values() {
        let domain_value = ["toy", "status", "-m", "--format=json", "--bogus"].map(OsString::from);
        let formats = Formats::builtin();
        let named = |parsed: &parser::ParsedOutput| {
            let matches = parsed.matches.as_ref().unwrap();
            requested_format(&Cli::command(), matches, &formats).unwrap()
        };
        let parsed = parser::parsed_output(Cli::command(), &domain_value);
        assert_eq!(named(&parsed), None);
        assert_eq!(parsed.color, ColorMode::Auto);

        let global_after_subcommand =
            ["toy", "status", "-fjson", "-cnever", "--bogus"].map(OsString::from);
        let parsed = parser::parsed_output(Cli::command(), &global_after_subcommand);
        assert_eq!(named(&parsed), Some(FormatName::JSON));
        assert_eq!(parsed.color, ColorMode::Never);
    }

    #[test]
    fn before_parse_hooks_receive_cli_visibility() {
        use clap::Command as ClapCommand;

        use crate::catalog::{CommandMeta, Exposure};

        let hidden = Rc::new(Cell::new(false));
        let observed = Rc::clone(&hidden);
        let mut app = App::<Cli>::new("toy")
            .command_meta(CommandMeta::new(["status"]).expose(Exposure::all().hide_from_cli()));
        app.before_parse.push(Box::new(move |_, command| {
            observed.set(
                command
                    .find_subcommand("status")
                    .is_some_and(ClapCommand::is_hide_set),
            );
            Some(ExitCode::SUCCESS)
        }));
        let code = app.run_from(["toy", "status"], |_| Ok(Status { pending: 0 }));
        assert_eq!(code, ExitCode::SUCCESS);
        assert!(hidden.get());
    }
}
