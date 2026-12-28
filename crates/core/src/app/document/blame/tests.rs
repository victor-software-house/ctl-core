use std::iter;

use clap::{
    Arg, ArgAction, Command,
    error::{ContextKind, ErrorKind},
    value_parser,
};

use super::{blamed, named};

fn toy() -> Command {
    Command::new("toy")
        .arg(
            Arg::new("priority")
                .long("priority")
                .value_parser(value_parser!(u8)),
        )
        .arg(
            Arg::new("fast")
                .long("fast")
                .action(ArgAction::SetTrue)
                .conflicts_with("slow"),
        )
        .arg(Arg::new("slow").long("slow").action(ArgAction::SetTrue))
        .arg(Arg::new("pair").long("pair").num_args(2))
        .arg(Arg::new("mode").long("mode").value_parser(["a", "b"]))
        .arg(Arg::new("id"))
}

fn built() -> Command {
    let mut command = toy();
    command.build();
    command
}

fn fail(args: &[&str]) -> clap::Error {
    toy()
        .try_get_matches_from(iter::once("toy").chain(args.iter().copied()))
        .unwrap_err()
}

fn id(arg: &Arg) -> &str {
    arg.get_id().as_str()
}

#[test]
fn an_invalid_value_names_its_argument_and_blames_the_value() {
    let error = fail(&["--priority=high"]);
    assert_eq!(error.kind(), ErrorKind::ValueValidation);
    let command = built();
    let supplied = command.get_arguments().collect::<Vec<_>>();
    let blamed = blamed(&error, &supplied).unwrap();
    assert_eq!(id(blamed.arg), "priority");
    assert!(blamed.on_input);
}

#[test]
fn a_value_outside_the_possible_values_names_its_argument_and_blames_the_value() {
    let error = fail(&["--mode=c"]);
    assert_eq!(error.kind(), ErrorKind::InvalidValue);
    let command = built();
    let supplied = command.get_arguments().collect::<Vec<_>>();
    let blamed = blamed(&error, &supplied).unwrap();
    assert_eq!(id(blamed.arg), "mode");
    assert!(blamed.on_input);
}

#[test]
fn a_conflict_names_both_arguments() {
    let error = fail(&["--fast", "--slow"]);
    assert_eq!(error.kind(), ErrorKind::ArgumentConflict);
    let command = built();
    let supplied = command.get_arguments().collect::<Vec<_>>();
    let invalid = named(&error, ContextKind::InvalidArg, &supplied);
    let prior = named(&error, ContextKind::PriorArg, &supplied);
    assert_eq!(
        invalid.iter().map(|arg| id(arg)).collect::<Vec<_>>(),
        ["fast"]
    );
    assert_eq!(
        prior.iter().map(|arg| id(arg)).collect::<Vec<_>>(),
        ["slow"]
    );
    assert!(!blamed(&error, &supplied).unwrap().on_input);
}

#[test]
fn a_value_under_num_args_names_its_argument() {
    let error = fail(&["--pair=a"]);
    assert_eq!(error.kind(), ErrorKind::WrongNumberOfValues);
    let command = built();
    let supplied = command.get_arguments().collect::<Vec<_>>();
    let blamed = blamed(&error, &supplied).unwrap();
    assert_eq!(id(blamed.arg), "pair");
    assert!(!blamed.on_input);
}
