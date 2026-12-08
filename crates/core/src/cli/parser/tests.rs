use clap::{Command, CommandFactory, Parser};

use super::{apply_defaults, assert_help_enabled};

#[derive(Parser)]
#[command(version, about = "toy", arg_required_else_help = true)]
struct Toy {
    #[command(subcommand)]
    command: ToyCmd,
}

#[derive(clap::Subcommand)]
enum ToyCmd {
    Status,
}

#[test]
fn verify_toy() {
    super::verify::<Toy>();
}

#[test]
fn derive_keeps_help_and_version() {
    let mut command = apply_defaults(Toy::command());
    assert!(command.is_args_override_self());
    command.build();
    let flags = command
        .get_arguments()
        .filter_map(|arg| arg.get_short().zip(arg.get_long()))
        .collect::<Vec<_>>();
    assert_eq!(
        (
            flags.contains(&('h', "help")),
            flags.contains(&('V', "version")),
        ),
        (true, true),
        "{flags:?}"
    );
    let status = command.find_subcommand("status").map(|status| {
        status
            .get_arguments()
            .any(|arg| arg.get_short() == Some('h'))
    });
    assert_eq!(status, Some(true));
    assert!(command.find_subcommand("help").is_some());
}

#[test]
fn defaults_apply_once() {
    let once = apply_defaults(Toy::command());
    let twice = super::with_help(once.clone());
    assert_eq!(once.get_arguments().count(), twice.get_arguments().count());
    assert_eq!(
        once.get_subcommands().count(),
        twice.get_subcommands().count()
    );
}

#[test]
fn preserves_bare_invocation_policy() {
    let command = apply_defaults(Toy::command().arg_required_else_help(false));
    assert!(!command.is_arg_required_else_help_set());
}

#[test]
#[should_panic(expected = "disable_help_flag is forbidden")]
fn rejects_disabled_help() {
    let command = Command::new("x").disable_help_flag(true);
    assert_help_enabled(&command);
}
