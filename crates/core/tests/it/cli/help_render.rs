//! Help extraction through the public semantic document.
use clap::CommandFactory;
use ctl_core::{ColorMode, RenderOptions, help};

use super::common::Toy;

fn help() -> String {
    help::document(Toy::command()).render(RenderOptions::new(ColorMode::Never).width(80))
}

#[test]
fn lists_commands() {
    let text = help();
    let missing: Vec<_> = ["Commands", "status"]
        .into_iter()
        .filter(|needle| !text.contains(needle))
        .collect();
    assert!(missing.is_empty(), "missing {missing:?} in {text}");
}

#[rstest::rstest]
#[case::format("--format")]
#[case::color("--color")]
#[case::no_color("--no-color")]
#[case::quiet("--quiet")]
#[case::dry_run("--dry-run")]
fn lists_output_flags(#[case] needle: &str) {
    let text = help();
    assert!(text.contains(needle), "missing {needle}");
}

#[test]
fn try_emit_skips_without_help() {
    let args = ["toy", "status"].map(String::from);
    assert!(!help::try_emit_from::<Toy>(&args).unwrap());
}

#[test]
fn try_emit_runs_on_help() {
    let args = ["toy", "--help"].map(String::from);
    assert!(help::try_emit_from::<Toy>(&args).unwrap());
}
