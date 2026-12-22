use clap::{Arg, Command};
use indoc::indoc;
use rstest::rstest;

use super::{
    attach_similarity, damerau_levenshtein, flag_takes_next_token, format_backtick_suggestions,
    format_did_you_mean, rank_candidates, rank_flag_candidates, rank_labeled_candidates,
};
use crate::model::{ErrorBody, ParseFailure};

#[rstest]
#[case::exact("status", "status", 0)]
#[case::empty_left("", "status", 6)]
#[case::empty_right("status", "", 6)]
#[case::transposition("braz", "barz", 1)]
#[case::substitution("statuz", "status", 1)]
#[case::deletion("skil", "skill", 1)]
#[case::insertion("formaz", "format", 1)]
#[case::unrelated("bogus", "format", 5)]
fn damerau_levenshtein_measures_edit_distance(
    #[case] left: &str,
    #[case] right: &str,
    #[case] expected: usize,
) {
    assert_eq!(damerau_levenshtein(left, right), expected);
}

#[rstest]
#[case::typo("statuz", &["status", "start", "stop"], &["status"])]
#[case::builtin_typo("skil", &["status", "skill", "describe"], &["skill"])]
#[case::prefix("desc", &["status", "describe", "deploy"], &["describe"])]
#[case::substring("mat", &["status", "format", "color"], &["format"])]
#[case::empty_query("   ", &["status", "format"], &[])]
#[case::no_false_positive("bogus", &["status", "format", "color"], &[])]
fn rank_candidates_matches_close_words_and_rejects_unrelated(
    #[case] query: &str,
    #[case] pool: &[&str],
    #[case] expected: &[&str],
) {
    let ranked = rank_candidates(query, pool, 3);
    assert_eq!(ranked, expected);
}

#[test]
fn one_character_alias_never_triggers_reverse_prefix_match() {
    let pairs = [
        ("status", "status"),
        ("s", "status"),
        ("sync", "sync"),
        ("serve", "serve"),
    ];
    assert_eq!(rank_labeled_candidates("synz", &pairs, 3), vec!["sync"]);
    assert_eq!(rank_labeled_candidates("serv", &pairs, 3), vec!["serve"]);
    assert_eq!(
        rank_labeled_candidates("z", &pairs, 0),
        Vec::<String>::new()
    );
}

#[rstest]
#[case::flag_typo("--formaz", &["--format", "--color", "--quiet"], &["--format"])]
#[case::flag_unrelated("--bogus", &["--format", "--color", "--quiet"], &[])]
#[case::short_ignored("-x", &["--format", "--color"], &[])]
fn rank_flag_candidates_strips_dashes_before_scoring(
    #[case] query: &str,
    #[case] pool: &[&str],
    #[case] expected: &[&str],
) {
    let ranked = rank_flag_candidates(query, pool, 3);
    assert_eq!(ranked, expected);
}

#[test]
fn rank_labeled_candidates_maps_aliases_and_keywords_to_unique_slugs() {
    let pairs = [
        ("auth", "auth"),
        ("login", "auth"),
        ("keyring", "auth"),
        ("providers", "providers"),
        ("backends", "providers"),
        ("", "ignored"),
    ];
    assert_eq!(rank_labeled_candidates("keyrin", &pairs, 3), vec!["auth"]);
    assert_eq!(
        rank_labeled_candidates("backnd", &pairs, 3),
        vec!["providers"]
    );
    assert_eq!(rank_labeled_candidates("auth", &pairs, 1), vec!["auth"]);
}

#[rstest]
#[case::empty(&[], "", "")]
#[case::one(&["skill"], "'skill'", "`skill`")]
#[case::two(&["skill", "status"], "'skill' or 'status'", "`skill` or `status`")]
#[case::three(
    &["skill", "status", "start"],
    "'skill', 'status', or 'start'",
    "`skill`, `status`, or `start`"
)]
fn formatters_join_suggestions_cleanly(
    #[case] items: &[&str],
    #[case] single_quoted: &str,
    #[case] backticked: &str,
) {
    let owned: Vec<String> = items.iter().map(|entry| (*entry).to_owned()).collect();
    assert_eq!(format_did_you_mean(&owned), single_quoted);
    assert_eq!(format_backtick_suggestions(&owned), backticked);
}

fn sample_command() -> Command {
    Command::new("toy")
        .arg(
            Arg::new("config")
                .short('c')
                .long("config")
                .visible_alias("cfg")
                .num_args(1),
        )
        .subcommand(Command::new("status").visible_alias("st"))
        .subcommand(
            Command::new("deploy").arg(
                Arg::new("env")
                    .long("env")
                    .value_parser(["staging", "production"]),
            ),
        )
}

#[test]
fn attach_similarity_handles_fallback_token_extraction_without_parse_context() {
    let cmd = sample_command();

    let sub_args = vec![
        "toy".to_owned(),
        "-c".to_owned(),
        "file.toml".to_owned(),
        "statuz".to_owned(),
    ];
    let sub_err = cmd
        .clone()
        .try_get_matches_from(&sub_args)
        .expect_err("unknown subcommand fails");
    let sub_body = attach_similarity(
        &sub_err,
        &cmd,
        None,
        &sub_args,
        &["skill"],
        ErrorBody::new("toy", "unrecognized subcommand")
            .code("usage")
            .with_text(indoc! {"
            error: unrecognized subcommand 'statuz'

            Usage: toy [OPTIONS] [COMMAND]
        "}),
    );
    assert_eq!(
        sub_body.parse.as_ref().map(|p| &p.suggested_subcommands),
        Some(&vec!["status".to_owned()])
    );

    let flag_args = vec![
        "toy".to_owned(),
        "--confiz=x".to_owned(),
        "status".to_owned(),
    ];
    let flag_err = cmd
        .clone()
        .try_get_matches_from(&flag_args)
        .expect_err("unknown long flag fails");
    let flag_body = attach_similarity(
        &flag_err,
        &cmd,
        None,
        &flag_args,
        &[],
        ErrorBody::new("toy", "unexpected argument '--confiz'").code("usage"),
    );
    assert_eq!(
        flag_body.parse.as_ref().map(|p| &p.suggested_arguments),
        Some(&vec!["--config".to_owned()])
    );
    assert!(flag_body.text().is_some_and(|t| {
        t.lines()
            .any(|line| line.trim() == "tip: did you mean '--config'?")
    }));

    let val_args = vec![
        "toy".to_owned(),
        "deploy".to_owned(),
        "--env=stagng".to_owned(),
    ];
    let val_err = cmd
        .clone()
        .try_get_matches_from(&val_args)
        .expect_err("invalid enum value fails");
    let deploy_cmd = cmd.find_subcommand("deploy").expect("deploy subcommand");
    let val_body = attach_similarity(
        &val_err,
        deploy_cmd,
        None,
        &val_args,
        &[],
        ErrorBody::new("toy", "invalid value 'stagng'").code("usage"),
    );
    assert_eq!(
        val_body.parse.as_ref().map(|p| &p.suggested_inputs),
        Some(&vec!["staging".to_owned()])
    );
}

#[test]
fn attach_similarity_preserves_existing_suggestions_and_checks_flag_arity() {
    let mut cmd = sample_command();
    cmd.build();
    assert!(flag_takes_next_token(&cmd, "--config"));
    assert!(!flag_takes_next_token(&cmd, "--config=a"));
    assert!(flag_takes_next_token(&cmd, "-c"));
    assert!(!flag_takes_next_token(&cmd, "-cc"));
    assert!(!flag_takes_next_token(&cmd, "status"));

    let args = vec!["toy".to_owned(), "statuz".to_owned()];
    let err = cmd
        .clone()
        .try_get_matches_from(&args)
        .expect_err("unknown subcommand fails");
    let existing = ErrorBody::new("toy", "already suggested")
        .code("usage")
        .with_text("error: a similar subcommand exists: 'status'")
        .parse(
            ParseFailure::new("invalid_subcommand")
                .suggested_subcommands(vec!["status".to_owned()]),
        );
    let preserved = attach_similarity(&err, &cmd, None, &args, &["skill"], existing);
    assert_eq!(
        preserved.parse.as_ref().map(|p| &p.suggested_subcommands),
        Some(&vec!["status".to_owned()])
    );
}
