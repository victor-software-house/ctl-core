//! Flatten mixins: shorts, longs, `--preview`, `-c` ownership.
use std::iter;

use clap::error::ErrorKind;
use clap::{Args, Command, CommandFactory, FromArgMatches, Parser};
use ctl_core::flags::switch;
use ctl_core::parser;
use ctl_core::prelude::*;

use super::common::{Toy, ToyCmd, parse};

#[test]
fn flatten_mixins_do_not_replace_the_root_long_about() {
    let command = Toy::command();
    assert_eq!(
        command.get_about().map(ToString::to_string).as_deref(),
        Some("toy")
    );
    assert!(command.get_long_about().is_none());
    assert!(SplitCmd::command().get_long_about().is_none());
    assert!(FileSplit::command().get_about().is_none());
    assert!(FileSplit::command().get_long_about().is_none());
}

#[test]
fn status_subcommand() {
    assert!(matches!(parse(&["status"]).command, ToyCmd::Status));
}

#[test]
fn format_short_and_long() {
    assert_eq!(
        parse(&["-f", "json", "status"]).output.format,
        Some(FormatName::JSON)
    );
    assert_eq!(
        parse(&["--format", "json", "status"]).output.format,
        Some(FormatName::JSON)
    );
    assert_ne!(
        parse(&["--format", "pretty", "status"]).output.format,
        Some(FormatName::JSON)
    );
}

#[test]
fn output_flags_work_after_the_subcommand() {
    let after = parse(&["status", "--format", "json", "--color", "never", "--quiet"]);
    assert_eq!(after.output.format, Some(FormatName::JSON));
    assert!(after.output.quiet);
    assert_eq!(after.output.color(), ColorMode::Never);
    assert_eq!(
        parse(&["status", "-f", "json", "-q"]).output.format,
        Some(FormatName::JSON)
    );
    assert_eq!(
        parse(&["status", "--no-color"]).output.color(),
        ColorMode::Never
    );
}

#[test]
fn format_args_flatten_is_global_after_the_verb() {
    let cli = SplitCmd::parse_from([
        "x", "status", "--format", "json", "--quiet", "--color", "never",
    ]);
    assert!(matches!(cli.command, ToyCmd::Status));
    assert_eq!(cli.format.format, Some(FormatName::JSON));
    assert!(cli.format.quiet);
    assert_eq!(cli.color.color(), ColorMode::Never);
}

#[test]
fn color_short_long_and_negation() {
    assert_eq!(
        parse(&["-c", "never", "status"]).output.color(),
        ColorMode::Never
    );
    assert_eq!(
        parse(&["--color", "always", "status"]).output.color(),
        ColorMode::Always
    );
    assert_eq!(
        parse(&["--no-color", "status"]).output.color(),
        ColorMode::Never
    );
}

#[test]
fn quiet_and_dry_run() {
    assert!(parse(&["-q", "status"]).output.quiet);
    assert!(parse(&["--quiet", "status"]).output.quiet);
    assert!(parse(&["-n", "status"]).dry.dry_run);
    assert!(parse(&["--dry-run", "status"]).dry.dry_run);
    assert!(parse(&["--preview", "status"]).dry.dry_run);
}

#[test]
fn defaults() {
    let cli = parse(&["status"]);
    assert_eq!(cli.output.format, None);
    assert_eq!(cli.output.color(), ColorMode::Auto);
    assert!(!cli.output.quiet);
    assert!(!cli.dry.dry_run);
}

#[test]
fn all_long_and_all_short() {
    #[rustfmt::skip]
    let long = parse(&[
        "--format", "json",
        "--color", "never",
        "--quiet",
        "--dry-run",
        "status",
    ]);
    assert!(long.output.format == Some(FormatName::JSON) && long.output.quiet && long.dry.dry_run);
    assert_eq!(long.output.color(), ColorMode::Never);
    let short = parse(&["-f", "json", "-c", "never", "-q", "-n", "status"]);
    assert!(
        short.output.format == Some(FormatName::JSON) && short.output.quiet && short.dry.dry_run
    );
}

#[rstest::rstest]
#[case::short_help("-h")]
#[case::long_help("--help")]
#[case::short_version("-V")]
#[case::long_version("--version")]
fn help_and_version_are_clap_display(#[case] flag: &str) {
    let err = parser::apply_defaults(Toy::command())
        .try_get_matches_from(["toy", flag])
        .unwrap_err();
    assert!(matches!(
        err.kind(),
        ErrorKind::DisplayHelp | ErrorKind::DisplayVersion
    ));
}

#[test]
fn missing_command_is_help() {
    let err = Toy::try_parse_from(["toy"]).unwrap_err();
    assert_eq!(
        err.kind(),
        ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand
    );
}

#[test]
fn parser_debug_assert() {
    verify::<Toy>();
}

#[test]
fn switch_follows_the_on_flag() {
    assert!(switch(true));
    assert!(!switch(false));
}

#[test]
fn last_format_wins() {
    assert_eq!(
        parse(&["--format", "json", "--format", "pretty", "status"])
            .output
            .format,
        Some(FormatName::PRETTY)
    );
}

#[test]
fn json_is_format_json_in_every_format_struct() {
    assert_eq!(
        parse(&["--json", "status"]).output.format,
        Some(FormatName::JSON)
    );
    assert_eq!(
        parse(&["status", "--json"]).output.format,
        Some(FormatName::JSON)
    );
    assert_eq!(
        SplitCmd::parse_from(["x", "status", "--json"])
            .format
            .format,
        Some(FormatName::JSON)
    );
    assert_eq!(
        FileSplit::parse_from(["x", "-f", "tasks.yaml", "--json", "status"])
            .format
            .format,
        Some(FormatName::JSON)
    );
}

#[rstest::rstest]
#[case::json_before_format(&["--json", "--format", "pretty", "status"])]
#[case::json_after_format(&["--format", "pretty", "status", "--json"])]
fn json_beside_another_format_is_a_usage_error(#[case] args: &[&str]) {
    let error = Toy::try_parse_from(iter::once("toy").chain(args.iter().copied())).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::ArgumentConflict, "{args:?}");
}

#[test]
fn json_beside_format_json_succeeds() {
    assert_eq!(
        parse(&["--format", "json", "status", "--json"])
            .output
            .format,
        Some(FormatName::JSON)
    );
}

#[test]
fn dry_run_preview_pair_still_parses() {
    assert!(parse(&["--dry-run", "--preview", "status"]).dry.dry_run);
    assert!(parse(&["--preview", "--dry-run", "status"]).dry.dry_run);
}

#[derive(Parser, Debug)]
struct Split {
    #[command(flatten)]
    format: FormatArgs,
    #[command(flatten)]
    color: ColorLong,
    #[arg(short = 'c', long)]
    config: Option<String>,
}

#[test]
fn color_long_leaves_short_c_for_config() {
    let cli = Split::parse_from(["x", "-c", "cfg.toml", "--color", "never", "-f", "json"]);
    assert_eq!(cli.config.as_deref(), Some("cfg.toml"));
    assert_eq!(cli.color.color(), ColorMode::Never);
    assert_eq!(cli.format.format, Some(FormatName::JSON));
}

#[derive(Parser, Debug)]
struct FileSplit {
    #[command(flatten)]
    format: FormatLong,
    #[command(flatten)]
    color: ColorLong,
    #[arg(short = 'f', long)]
    file: Option<String>,
    #[command(subcommand)]
    command: ToyCmd,
}

#[test]
fn format_long_leaves_short_f_for_file() {
    let cli = FileSplit::parse_from([
        "x",
        "-f",
        "tasks.yaml",
        "status",
        "--format",
        "json",
        "--quiet",
        "--no-color",
    ]);
    assert_eq!(cli.file.as_deref(), Some("tasks.yaml"));
    assert_eq!(cli.format.format, Some(FormatName::JSON));
    assert!(cli.format.quiet);
    assert_eq!(cli.color.color(), ColorMode::Never);
}

#[derive(Parser, Debug)]
struct SplitCmd {
    #[command(flatten)]
    format: FormatArgs,
    #[command(flatten)]
    color: ColorLong,
    #[command(subcommand)]
    command: ToyCmd,
}

#[test]
fn output_flag_groups_include_flattened_members() {
    let group_args = |cmd: Command, id: &str| -> Vec<String> {
        let mut args: Vec<String> = cmd
            .get_groups()
            .find(|group| group.get_id() == id)
            .expect("expected flag ArgGroup")
            .get_args()
            .map(ToString::to_string)
            .collect();
        args.sort();
        args
    };

    assert_eq!(
        group_args(OutputArgs::augment_args(Command::new("x")), "OutputArgs"),
        vec!["color", "format", "no_color", "quiet", "stream"]
    );
    assert_eq!(
        group_args(FormatArgs::augment_args(Command::new("x")), "FormatArgs"),
        vec!["format", "quiet", "stream"]
    );
    assert_eq!(
        group_args(FormatLong::augment_args(Command::new("x")), "FormatLong"),
        vec!["format", "quiet", "stream"]
    );
}

#[test]
fn output_flag_structs_update_from_arg_matches() {
    let mut output = OutputArgs::default();
    let matches = OutputArgs::augment_args(Command::new("x"))
        .try_get_matches_from(["x", "--json", "--no-color", "--quiet", "--stream"])
        .expect("output args parse");
    output
        .update_from_arg_matches(&matches)
        .expect("output args update");
    assert_eq!(output.format, Some(FormatName::JSON));
    assert_eq!(output.color(), ColorMode::Never);
    assert!(output.quiet);
    assert!(output.stream);

    let mut format = FormatArgs::default();
    let matches = FormatArgs::augment_args(Command::new("x"))
        .try_get_matches_from(["x", "-f", "json", "--quiet", "--stream"])
        .expect("format args parse");
    format
        .update_from_arg_matches(&matches)
        .expect("format args update");
    assert_eq!(format.format, Some(FormatName::JSON));
    assert!(format.quiet);
    assert!(format.stream);

    let mut format_long = FormatLong::default();
    let matches = FormatLong::augment_args(Command::new("x"))
        .try_get_matches_from(["x", "--format", "json", "--quiet", "--stream"])
        .expect("format long parse");
    format_long
        .update_from_arg_matches(&matches)
        .expect("format long update");
    assert_eq!(format_long.format, Some(FormatName::JSON));
    assert!(format_long.quiet);
    assert!(format_long.stream);
}
