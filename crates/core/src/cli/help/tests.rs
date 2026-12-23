use clap::{CommandFactory, Parser};

use super::{Detail, detail, document, help_command, try_emit_from};
use crate::color::ColorMode;
use crate::flags::{DryRunArgs, OutputArgs};
use crate::render::RenderOptions;

#[derive(Parser)]
#[command(version, about = "toy ctl", arg_required_else_help = true)]
struct Toy {
    #[command(flatten)]
    output: OutputArgs,
    #[command(flatten)]
    dry: DryRunArgs,
    #[command(subcommand)]
    command: ToyCmd,
}

#[derive(clap::Subcommand)]
enum ToyCmd {
    /// Show status.
    Status(StatusArgs),
    /// Group commands.
    Group {
        #[command(subcommand)]
        command: GroupCmd,
    },
}

#[derive(clap::Subcommand)]
enum GroupCmd {
    /// Show a nested item.
    Show,
}

#[derive(clap::Args)]
struct StatusArgs {
    /// Domain text that may begin with a hyphen.
    #[arg(short = 'm', long, allow_hyphen_values = true)]
    message: Option<String>,
}

#[test]
fn document_lists_commands_and_flags() {
    let text = document(Toy::command()).render(RenderOptions::new(ColorMode::Never).width(80));
    let expected = ["Commands", "status", "--dry-run", "--format", "--no-color"];
    let missing: Vec<&str> = expected
        .into_iter()
        .filter(|needle| !text.contains(needle))
        .collect();
    assert!(
        missing.is_empty(),
        "help document missing expected entries {missing:?}: {text}"
    );
}

#[test]
fn colorless_help_has_no_ansi() {
    let text = document(Toy::command()).render(RenderOptions::new(ColorMode::Never).width(80));
    assert!(!text.contains('\u{1b}'));
}

#[test]
fn long_usage_wraps_to_the_render_width() {
    let command = clap::Command::new("refresh")
        .bin_name("forkctl patch refresh")
        .arg(
            clap::Arg::new("rewrite")
                .long("rewrite-below")
                .action(clap::ArgAction::SetTrue),
        )
        .arg(clap::Arg::new("name").value_name("NAME"));
    let text = document(command).render(RenderOptions::new(ColorMode::Never).width(40));
    assert!(text.lines().all(|line| line.chars().count() <= 40));
    assert_eq!(
        text.lines().take(2).collect::<Vec<_>>(),
        ["Usage: forkctl patch refresh [OPTIONS]", "[NAME]"]
    );
}

#[test]
fn help_names_a_variable_unless_it_is_hidden() {
    let command = clap::Command::new("toy")
        .arg(clap::Arg::new("config").long("config").env("TOY_CONFIG"))
        .arg(
            clap::Arg::new("token")
                .long("token")
                .env("TOY_TOKEN")
                .hide_env(true),
        );
    let text = document(command).render(RenderOptions::new(ColorMode::Never).width(80));
    assert_eq!(
        (
            text.contains("[env: TOY_CONFIG]"),
            text.contains("TOY_TOKEN"),
        ),
        (true, false),
        "{text}"
    );
}

#[rstest::rstest]
#[case::short_flag(&["toy", "-h"], Detail::Short)]
#[case::long_flag(&["toy", "--help"], Detail::Long)]
#[case::short_before_long(&["toy", "-h", "--help"], Detail::Short)]
#[case::long_before_short(&["toy", "--help", "-h"], Detail::Long)]
#[case::clustered_short_flag(&["toy", "status", "-qh"], Detail::Short)]
#[case::help_as_value_then_short(&["toy", "status", "-m", "--help", "-h"], Detail::Short)]
#[case::help_subcommand(&["toy", "help", "status"], Detail::Long)]
fn the_detail_follows_the_help_flag_clap_reads(#[case] args: &[&str], #[case] expected: Detail) {
    let args = args.iter().copied().map(String::from).collect::<Vec<_>>();
    assert_eq!(detail(&Toy::command(), &args), expected, "{args:?}");
}

#[test]
fn help_subcommand_selects_the_requested_command() {
    let args = ["toy", "help", "status"].map(String::from);
    assert_eq!(help_command(&Toy::command(), &args).0.get_name(), "status");
}

#[test]
fn subcommand_help_keeps_parent_usage_and_globals() {
    let (command, path) = help_command(
        &Toy::command(),
        &["toy", "status", "--help"].map(String::from),
    );
    assert_eq!(command.get_bin_name(), Some("ctl-core status"));
    assert_eq!(path, vec!["status"]);
    assert!(command.get_arguments().any(|arg| arg.get_id() == "format"));
}

#[test]
fn nested_help_subcommand_selects_the_requested_command() {
    let args = ["toy", "group", "help", "show"].map(String::from);
    assert_eq!(help_command(&Toy::command(), &args).0.get_name(), "show");
}

#[test]
fn try_emit_skips_without_help() {
    let args = ["toy", "status"]
        .into_iter()
        .map(String::from)
        .collect::<Vec<_>>();
    assert!(!try_emit_from::<Toy>(&args).unwrap());
}

#[test]
fn try_emit_ignores_help_used_as_a_domain_value() {
    let args = ["toy", "status", "-m", "--help"]
        .into_iter()
        .map(String::from)
        .collect::<Vec<_>>();
    assert!(!try_emit_from::<Toy>(&args).unwrap());
}

#[test]
fn try_emit_ignores_help_after_separator() {
    let args = ["toy", "status", "--", "--help"]
        .into_iter()
        .map(String::from)
        .collect::<Vec<_>>();
    assert!(!try_emit_from::<Toy>(&args).unwrap());
}

#[test]
fn try_emit_does_not_claim_bare_invocation() {
    let args = ["toy"].map(String::from);
    assert!(!try_emit_from::<Toy>(&args).unwrap());
}
