//! The wording of each problem type, and a process default that replaces it.

use ctl_input::format::{Fault, Raise};
use ctl_input::{EnglishMessages, Messages};
use rstest::rstest;

fn say(fault: &Fault) -> String {
    EnglishMessages.message(fault)
}

#[rstest]
#[case::syntax(
    Fault::Syntax {
        detail: "unclosed bracket".to_owned(),
    },
    "unclosed bracket"
)]
#[case::duplicate_key(
    Fault::DuplicateKey {
        key: "prefix".to_owned(),
    },
    "duplicate key `prefix`"
)]
#[case::merge_key(Fault::MergeKey, "merge key `<<` is not allowed")]
#[case::expected_shape(
    Fault::ExpectedShape {
        expected: "a mapping".to_owned(),
        found: "a sequence".to_owned(),
    },
    "expected a mapping, found a sequence"
)]
#[case::invalid_input(
    Fault::InvalidInput {
        detail: "port must not be 0".to_owned(),
    },
    "port must not be 0"
)]
#[case::unknown_field(
    Fault::UnknownField {
        field: "extra".to_owned(),
        expected: vec!["a", "b"],
    },
    "unknown field `extra`, expected one of `a`, `b`"
)]
#[case::unknown_field_none_expected(
    Fault::UnknownField {
        field: "extra".to_owned(),
        expected: Vec::new(),
    },
    "unknown field `extra`, there are no fields"
)]
#[case::unknown_variant(
    Fault::UnknownVariant {
        variant: "Round".to_owned(),
        expected: vec!["Empty"],
    },
    "unknown variant `Round`, expected one of `Empty`"
)]
#[case::unknown_variant_none_expected(
    Fault::UnknownVariant {
        variant: "Round".to_owned(),
        expected: Vec::new(),
    },
    "unknown variant `Round`, there are no variants"
)]
#[case::missing_field(Fault::MissingField { field: "port" }, "missing field `port`")]
fn english_words_each_problem_type_without_a_parser_option(
    #[case]
    #[by_ref]
    fault: &Fault,
    #[case] words: &str,
) {
    assert_eq!(say(fault), words);
    assert_eq!(fault.to_string(), words);
}

#[test]
fn a_limit_names_where_to_raise_it() {
    let limit = |raise| Fault::Limit {
        name: "max_depth",
        limit: "2".to_owned(),
        raise,
    };
    assert_eq!(
        say(&limit(Raise::InRepository)),
        "exceeds max_depth (2); raise limits.max_depth in .config/input.toml"
    );
    assert_eq!(
        say(&limit(Raise::InProcess)),
        "exceeds max_depth (2); raise max_depth in the tool's process default, which reads .config/input.<ext>"
    );
}

#[test]
fn a_limit_a_cli_format_found_is_worded_as_one_of_a_text_in_memory() {
    let fault = Fault::limit("max_depth", 2);
    assert!(matches!(
        &fault,
        Fault::Limit { name: "max_depth", limit, raise: Raise::InRepository } if limit == "2"
    ));
    assert_eq!(
        say(&fault),
        "exceeds max_depth (2); raise limits.max_depth in .config/input.toml"
    );
}
