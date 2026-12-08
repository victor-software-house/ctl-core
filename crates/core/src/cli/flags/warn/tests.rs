use super::{FlagClash, FlagWarning, chassis_warnings, warn_opposites};

fn clashes(args: &[&str]) -> Vec<FlagClash> {
    chassis_warnings(args.iter().copied())
        .into_iter()
        .map(|warning| warning.clash)
        .collect()
}

#[test]
fn equals_form_is_an_occurrence() {
    assert_eq!(
        clashes(&["--format=json", "--format=pretty"]),
        [FlagClash::Repeated]
    );
    assert_eq!(
        clashes(&["--color=always", "--color=never"]),
        [FlagClash::Repeated]
    );
}

#[test]
fn peek_does_not_eat_the_following_flag() {
    let hits = clashes(&["--color", "--no-color"]);
    assert!(hits.contains(&FlagClash::Contradictory), "{hits:?}");
}

#[test]
fn stops_at_double_dash() {
    assert_eq!(
        clashes(&["--format", "json", "--", "--format", "pretty"]),
        Vec::<FlagClash>::new()
    );
    assert_eq!(
        warn_opposites(["--pr", "--", "--no-pr"], &["--pr"], &["--no-pr"]),
        Vec::<FlagWarning>::new()
    );
}

#[test]
fn repeated_no_color() {
    assert_eq!(
        clashes(&["--no-color", "--no-color"]),
        [FlagClash::Repeated]
    );
}

#[test]
fn short_and_long_color_is_repeated() {
    assert_eq!(
        clashes(&["-c", "always", "--color", "never"]),
        [FlagClash::Repeated]
    );
}
