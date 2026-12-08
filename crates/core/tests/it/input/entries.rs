//! Top-level YAML entries, spans, limits, and tagged values.
use std::collections::BTreeMap;

use ctl_core::indoc;
use ctl_core::input::{Input, Limits, Tagged, Written};
use serde::Deserialize;
use serde::de::IgnoredAny;

/// The key, the value as written, how it is written and the string, of each
/// top-level entry.
fn listing(input: &Input) -> Vec<(String, String, Written, Option<String>)> {
    input
        .top_level()
        .unwrap_or_default()
        .into_iter()
        .map(|entry| {
            (
                entry.key,
                input.text()[entry.value].to_owned(),
                entry.written,
                entry.string,
            )
        })
        .collect()
}

fn row(
    key: &str,
    value: &str,
    written: Written,
    string: Option<&str>,
) -> (String, String, Written, Option<String>) {
    (
        key.to_owned(),
        value.to_owned(),
        written,
        string.map(str::to_owned),
    )
}

#[test]
fn the_top_level_lists_each_entry_with_its_span_style_and_string() {
    let input = Input::new(
        "page.yaml",
        indoc! {r#"
        plain: a plain value
        single: 'it''s'
        double: "tab\there"
        folded: >
          one
          two
        literal: |
          line
        number: 12
        flag: true
        nothing: null
        yes_text: yes
        list: [a, b]
        map:
          k: v
        "#},
    );
    assert_eq!(
        listing(&input),
        [
            row(
                "plain",
                "a plain value",
                Written::Plain,
                Some("a plain value")
            ),
            row("single", "'it''s'", Written::SingleQuoted, Some("it's")),
            row(
                "double",
                r#""tab\there""#,
                Written::DoubleQuoted,
                Some("tab\there")
            ),
            row(
                "folded",
                indoc! {"
                    >
                      one
                      two"},
                Written::Folded,
                Some("one two\n"),
            ),
            row(
                "literal",
                indoc! {"
                    |
                      line"},
                Written::Literal,
                Some("line\n"),
            ),
            row("number", "12", Written::Plain, None),
            row("flag", "true", Written::Plain, None),
            row("nothing", "null", Written::Plain, None),
            row("yes_text", "yes", Written::Plain, Some("yes")),
            row("list", "[a, b]", Written::Collection, None),
            row("map", "k: v", Written::Collection, None),
        ]
    );
}

#[test]
fn an_anchor_an_alias_and_a_tag_leave_the_span_of_the_value() {
    let input = Input::new(
        "page.yaml",
        indoc! {"
        a: &x text
        b: *x
        c: !!str 12
        d: &y !!str t
        "},
    );
    assert_eq!(
        listing(&input),
        [
            row("a", "text", Written::Plain, Some("text")),
            row("b", "*x", Written::Alias, Some("text")),
            row("c", "12", Written::Plain, Some("12")),
            row("d", "t", Written::Plain, Some("t")),
        ]
    );
}

#[test]
fn a_key_with_an_anchor_or_a_tag_keeps_its_entry() {
    let input = Input::new(
        "page.yaml",
        indoc! {r#"
        &a plain: 1
        &b 'single': 2
        !!str "double": 3
        !!str 4: 4
        &c !!str both: 5
        !!str &d reversed: 6
        ? &e explicit
        : 7
        "#},
    );
    assert_eq!(
        listing(&input),
        [
            row("plain", "1", Written::Plain, None),
            row("single", "2", Written::Plain, None),
            row("double", "3", Written::Plain, None),
            row("4", "4", Written::Plain, None),
            row("both", "5", Written::Plain, None),
            row("reversed", "6", Written::Plain, None),
            row("explicit", "7", Written::Plain, None),
        ]
    );
}

#[test]
fn a_flow_root_key_with_an_anchor_or_a_tag_keeps_its_entry() {
    let input = Input::new("page.yaml", "{ &a x: 1, !!str y: 2, &b !!str 'z': 3 }\n");
    let keys: Vec<_> = listing(&input).into_iter().map(|row| row.0).collect();
    assert_eq!(keys, ["x", "y", "z"]);
}

#[test]
fn a_non_finite_float_is_a_value_that_is_no_string() {
    let input = Input::new(
        "page.yaml",
        indoc! {"
        up: .inf
        down: -.inf
        none: .NaN
        after: text
        "},
    );
    assert_eq!(
        listing(&input),
        [
            row("up", ".inf", Written::Plain, None),
            row("down", "-.inf", Written::Plain, None),
            row("none", ".NaN", Written::Plain, None),
            row("after", "text", Written::Plain, Some("text")),
        ]
    );
}

#[test]
fn parse_still_refuses_a_non_finite_float_it_cannot_type() {
    #[derive(Debug, Deserialize)]
    #[serde(untagged)]
    #[expect(
        dead_code,
        reason = "The test reads the refusal, and no variant is read."
    )]
    // ast-grep-ignore: serde-buffered-input -- tests untagged float refusal
    enum Anything {
        Text(String),
        Number(f64),
    }
    let input = Input::new("page.yaml", "up: .inf\n");
    let refused = input
        .parse::<BTreeMap<String, Anything>>()
        .unwrap_err()
        .to_string();
    assert!(refused.contains("non-finite"), "{refused}");
}

#[test]
fn a_key_that_is_a_number_or_a_null_is_listed_by_its_text() {
    let input = Input::new(
        "page.yaml",
        indoc! {"
        1: one
        'two': 2
        null: n
        true: t
        z: w
        "},
    );
    assert_eq!(
        listing(&input),
        [
            row("1", "one", Written::Plain, Some("one")),
            row("two", "2", Written::Plain, None),
            row("null", "n", Written::Plain, Some("n")),
            row("true", "t", Written::Plain, Some("t")),
            row("z", "w", Written::Plain, Some("w")),
        ]
    );
}

#[test]
fn a_key_of_another_type_takes_its_own_span_beside_a_string_key() {
    let input = Input::new(
        "page.yaml",
        indoc! {"
        1: one
        '1': two
        null: n
        'null': m
        "},
    );
    assert_eq!(
        listing(&input),
        [
            row("1", "one", Written::Plain, Some("one")),
            row("1", "two", Written::Plain, Some("two")),
            row("null", "n", Written::Plain, Some("n")),
            row("null", "m", Written::Plain, Some("m")),
        ]
    );
}

#[test]
fn a_sequence_or_mapping_as_a_key_is_left_out_and_drops_nothing_after_it() {
    let input = Input::new(
        "page.yaml",
        indoc! {"
        ? [a, b]
        : v
        z: w
        ? {c: d}
        : u
        y: x
        "},
    );
    assert_eq!(
        listing(&input),
        [
            row("z", "w", Written::Plain, Some("w")),
            row("y", "x", Written::Plain, Some("x")),
        ]
    );
}

#[test]
fn an_alias_as_a_key_is_left_out_and_drops_nothing_after_it() {
    let input = Input::new(
        "page.yaml",
        indoc! {"
        k: &k key
        *k : v
        z: w
        "},
    );
    assert_eq!(
        listing(&input),
        [
            row("k", "key", Written::Plain, Some("key")),
            row("z", "w", Written::Plain, Some("w")),
        ]
    );
}

const SEQUENCE_ROOT: &str = indoc! {"
    - a
    - b
"};

const DUPLICATE_KEYS: &str = indoc! {"
    a: one
    a: two
    b: three
"};

const MERGE_KEY: &str = indoc! {"
    base: &b {x: 1}
    <<: *b
    t: text
"};

#[rstest::rstest]
fn a_root_that_is_no_mapping_has_no_entries(
    #[values(SEQUENCE_ROOT, "just text\n", "", "12\n")] text: &str,
) {
    let input = Input::new("page.yaml", text);
    assert_eq!(input.top_level().unwrap(), []);
}

#[rstest::rstest]
#[case::duplicate(
    DUPLICATE_KEYS,
    [row("a", "one", Written::Plain, Some("one")), row("a", "two", Written::Plain, Some("two")), row("b", "three", Written::Plain, Some("three"))]
)]
#[case::merge(
    MERGE_KEY,
    [row("base", "{x: 1}", Written::Collection, None), row("<<", "*b", Written::Alias, None), row("t", "text", Written::Plain, Some("text"))]
)]
fn a_duplicate_key_and_a_merge_key_are_entries_that_parse_refuses(
    #[case] text: &str,
    #[case]
    #[by_ref]
    expected: &[(String, String, Written, Option<String>); 3],
) {
    let input = Input::new("page.yaml", text);
    assert_eq!(listing(&input), expected.as_slice());
    let error = input.parse::<IgnoredAny>().unwrap_err();
    assert!(error.to_string().contains("page.yaml:"), "{error}");
}

#[test]
fn a_text_past_a_limit_is_refused_with_the_limit_named() {
    let limits = Limits {
        max_depth: Some(2),
        ..Limits::NONE
    };
    let input = Input::new("page.yaml", "a: {b: {c: {d: 1}}}\n").limits(limits);
    let refused = input.top_level().unwrap_err();
    assert!(refused.to_string().contains("max_depth"), "{refused}");
}

#[test]
fn a_frontmatter_entry_is_placed_in_the_whole_file() {
    let file = Input::new(
        "note.md",
        indoc! {"
            ---
            title: A page
            ---
            body
        "},
    );
    let (matter, _) = file.frontmatter().unwrap();
    let entries = matter.top_level().unwrap();
    assert_eq!(&matter.text()[entries[0].value.clone()], "A page");
}

/// A setting that is a list or a word, read as serde reads an untagged enum.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(untagged)]
// ast-grep-ignore: serde-buffered-input -- tests Tagged<T> with untagged enum
enum Setting {
    List(Vec<String>),
    Word(String),
}

#[derive(Debug, Deserialize, PartialEq)]
struct Tags {
    styles: Tagged<Setting>,
    level: Tagged<Setting>,
}

#[test]
fn a_field_keeps_its_tag_and_an_untagged_enum_reads_the_plain_value() {
    let input = Input::new(
        "hakkiri.yaml",
        indoc! {"
        styles: !override [Acme]
        level: warning
    "},
    );
    let tags: Tags = input.parse().unwrap();
    assert_eq!(
        tags.styles,
        Tagged(
            Setting::List(vec!["Acme".to_owned()]),
            Some("!override".to_owned())
        )
    );
    assert_eq!(
        tags.level,
        Tagged(Setting::Word("warning".to_owned()), None)
    );
}
