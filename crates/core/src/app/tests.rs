use std::cell::Cell;
use std::ffi::OsString;
use std::io::{Error as IoError, ErrorKind};
use std::process::ExitCode;
use std::rc::Rc;

use clap::{CommandFactory, Parser, Subcommand};
use ctl_text::Style;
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
    let underline = Style::new().effects(Effects::UNDERLINE);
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
    let closed = || Err(IoError::from(ErrorKind::BrokenPipe));
    let other = || Err(IoError::other("disk full"));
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
    let app =
        App::<Cli>::new("toy").view(|_| View::new(&PRETTY, ColorMode::Auto).quiet(true).width(80));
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
