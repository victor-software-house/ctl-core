use rstest::rstest;

use super::{
    damerau_levenshtein, format_backtick_suggestions, format_did_you_mean, rank_candidates,
    rank_flag_candidates, rank_labeled_candidates,
};

#[rstest]
#[case::exact("status", "status", 0)]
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
#[case::no_false_positive("bogus", &["status", "format", "color"], &[])]
fn rank_candidates_matches_close_words_and_rejects_unrelated(
    #[case] query: &str,
    #[case] pool: &[&str],
    #[case] expected: &[&str],
) {
    let ranked = rank_candidates(query, pool, 3);
    assert_eq!(ranked, expected);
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
    ];
    assert_eq!(rank_labeled_candidates("keyrin", &pairs, 3), vec!["auth"]);
    assert_eq!(
        rank_labeled_candidates("backnd", &pairs, 3),
        vec!["providers"]
    );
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
