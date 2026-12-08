use std::ffi::OsString;

use clap::{Arg, Command};

use super::{Selected, selected};

fn toy() -> Command {
    Command::new("toy")
        .infer_subcommands(true)
        .arg(Arg::new("name").long("name").global(true))
        .subcommand(
            Command::new("add")
                .infer_subcommands(true)
                .arg(Arg::new("priority").long("priority"))
                .subcommand(
                    Command::new("label")
                        .infer_subcommands(true)
                        .arg(Arg::new("title").long("title"))
                        .subcommand(Command::new("remove")),
                ),
        )
        .subcommand(Command::new("sync").short_flag('S').long_flag("sync"))
}

fn raw(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}

fn found(args: &[&str]) -> Option<(Vec<String>, usize)> {
    selected(&toy(), &raw(args)).map(|Selected { path, at }| (path, at))
}

fn names(path: &[&str]) -> Vec<String> {
    path.iter().map(ToString::to_string).collect()
}

#[test]
fn the_root_takes_its_tokens_after_the_binary_name() {
    assert_eq!(found(&["toy"]), Some((names(&[]), 1)));
    assert_eq!(found(&["toy", "--name", "x"]), Some((names(&[]), 1)));
}

#[test]
fn a_subcommand_takes_its_tokens_after_its_name() {
    assert_eq!(found(&["toy", "add"]), Some((names(&["add"]), 2)));
    assert_eq!(
        found(&["toy", "add", "--priority", "2"]),
        Some((names(&["add"]), 2))
    );
}

#[test]
fn a_subcommand_two_levels_deep_takes_them_after_the_innermost_name() {
    assert_eq!(
        found(&["toy", "add", "label", "--title", "x"]),
        Some((names(&["add", "label"]), 3))
    );
    assert_eq!(
        found(&["toy", "add", "label", "remove"]),
        Some((names(&["add", "label", "remove"]), 4))
    );
}

#[test]
fn root_options_before_the_subcommand_name_come_first() {
    assert_eq!(
        found(&["toy", "--name", "x", "add", "label"]),
        Some((names(&["add", "label"]), 5))
    );
    assert_eq!(
        found(&["toy", "--name=x", "add"]),
        Some((names(&["add"]), 3))
    );
}

#[test]
fn an_option_value_that_spells_a_subcommand_is_a_value() {
    assert_eq!(
        found(&["toy", "--name", "add", "add"]),
        Some((names(&["add"]), 4))
    );
}

#[test]
fn an_inferred_subcommand_reads_as_its_name() {
    assert_eq!(found(&["toy", "ad"]), Some((names(&["add"]), 2)));
    assert_eq!(
        found(&["toy", "ad", "lab"]),
        Some((names(&["add", "label"]), 3))
    );
}

#[test]
fn a_flag_subcommand_reads_as_its_name() {
    assert_eq!(found(&["toy", "-S"]), Some((names(&["sync"]), 2)));
    assert_eq!(found(&["toy", "--sync"]), Some((names(&["sync"]), 2)));
    assert_eq!(
        found(&["toy", "--name", "x", "--sync"]),
        Some((names(&["sync"]), 4))
    );
}

#[test]
fn tokens_after_a_double_dash_select_nothing() {
    assert_eq!(
        found(&["toy", "add", "--", "label"]),
        Some((names(&["add"]), 2))
    );
}
