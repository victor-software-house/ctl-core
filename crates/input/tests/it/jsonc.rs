//! JSONC grammar: line comments, block comments, trailing commas, exact error
//! positions after comments, and strict JSON rejections preserved.

use ctl_input::format::{JSON, JSONC};
use ctl_input::{Input, Limits};
use indoc::indoc;
use rstest::rstest;
use serde::Deserialize;
use serde::de::IgnoredAny;

#[derive(Debug, Deserialize, PartialEq, Eq)]
struct Config {
    url: String,
    ports: Vec<u16>,
    enabled: bool,
}

fn jsonc(text: &str) -> Input {
    Input::new_with_format("app.jsonc", text, &JSONC)
}

#[test]
fn comments_and_trailing_commas_parse_and_preserve_strings() {
    let text = indoc! {r#"
        // Leading line comment
        /* Leading block comment
           spanning two lines */
        {
          // String containing comment markers stays intact
          "url": "https://example.com/a/*b*/", /* inline block */
          "ports": [
            80,
            443, // trailing comma in array
          ],
          "enabled": /**/ true, // trailing comma in object
        }
        /* Trailing block comment */ // Trailing line comment without newline"#};
    let config: Config = jsonc(text).parse().unwrap();
    assert_eq!(
        config,
        Config {
            url: "https://example.com/a/*b*/".to_owned(),
            ports: vec![80, 443],
            enabled: true,
        }
    );
}

#[test]
fn adjacent_comments_stars_and_crlf_comments_parse() {
    let text =
        "/*a*//* * * */{\"url\": \"x\", \"ports\": [1, /* */ ], \"enabled\": false,}//eof\r\n";
    let config: Config = jsonc(text).parse().unwrap();
    assert_eq!(config.ports, [1]);
    assert!(!config.enabled);
}

const STRICT_LINE_COMMENT: &str = indoc! {"
    // comment
    {}
"};

#[rstest]
#[case::line_comment(STRICT_LINE_COMMENT)]
#[case::block_comment("/* comment */ {}")]
#[case::object_trailing_comma(r#"{"a": 1,}"#)]
#[case::array_trailing_comma("[1,]")]
fn strict_json_still_refuses_comments_and_trailing_commas(#[case] text: &str) {
    let result = Input::new_with_format("strict.json", text, &JSON).parse::<IgnoredAny>();
    assert!(result.is_err(), "strict JSON accepted: {text}");
}

#[test]
fn unclosed_block_comment_reports_opening_position() {
    let text = indoc! {r#"
        {
          "a": 1,
          /* unclosed comment
        }
    "#};
    let error = jsonc(text).parse::<IgnoredAny>().unwrap_err();
    assert_eq!(error.problems.len(), 1, "{error}");
    assert_eq!(error.problems[0].line, Some(3));
    assert_eq!(error.problems[0].column, Some(3));
    assert_eq!(error.problems[0].message, "a block comment is not closed");

    let slash_star_slash = jsonc("/*/ {}");
    let error = slash_star_slash.parse::<IgnoredAny>().unwrap_err();
    assert_eq!(error.problems[0].message, "a block comment is not closed");

    let trailing = jsonc(indoc! {r#"
        {"a": 1}
        /* trailing unclosed"#});
    let error = trailing.parse::<IgnoredAny>().unwrap_err();
    assert_eq!(error.problems[0].line, Some(2));
    assert_eq!(error.problems[0].column, Some(1));
    assert_eq!(error.problems[0].message, "a block comment is not closed");
}

#[rstest]
#[case::leading_array_comma("[,]")]
#[case::leading_object_comma("{,}")]
#[case::double_array_comma("[1,,]")]
#[case::double_object_comma(r#"{"a": 1,,}"#)]
#[case::missing_object_value(r#"{"a":}"#)]
#[case::trailing_slash(r#"{"a": 1} /"#)]
#[case::only_block_comment("/* only a comment */")]
#[case::only_line_comment("// only a comment")]
fn invalid_commas_and_stray_slashes_are_refused(#[case] text: &str) {
    let result = jsonc(text).parse::<IgnoredAny>();
    assert!(result.is_err(), "JSONC accepted invalid input: {text}");
}

#[test]
fn errors_after_multiline_comments_keep_exact_line_and_column() {
    let text = indoc! {r#"
        /* line 1
           line 2
           line 3 */
        {
          // line 5
          "a": 1,
          "a": 2,
        }
    "#};
    let error = jsonc(text).parse::<IgnoredAny>().unwrap_err();
    assert_eq!(error.problems.len(), 1, "{error}");
    assert_eq!(error.problems[0].line, Some(7));
    assert_eq!(error.problems[0].column, Some(3));
    assert_eq!(error.problems[0].message, "duplicate key `a`");
}

#[test]
fn jsonc_enforces_max_depth() {
    let deep = jsonc("/* c */ [[[[1]]]]").limits(Limits {
        max_depth: Some(3),
        ..Limits::NONE
    });
    let error = deep.parse::<IgnoredAny>().unwrap_err();
    assert!(error.to_string().contains("max_depth (3)"), "{error}");
}

#[test]
fn jsonc_enforces_max_nodes() {
    let wide = jsonc("[1, 2, 3, 4,]").limits(Limits {
        max_nodes: Some(3),
        ..Limits::NONE
    });
    let error = wide.parse::<IgnoredAny>().unwrap_err();
    assert!(error.to_string().contains("max_nodes (3)"), "{error}");
}

#[test]
fn jsonc_enforces_max_reader_input_bytes() {
    let big = jsonc("/* long comment */ {}").limits(Limits {
        max_reader_input_bytes: Some(10),
        ..Limits::NONE
    });
    let error = big.parse::<IgnoredAny>().unwrap_err();
    assert!(
        error.to_string().contains("max_reader_input_bytes (10)"),
        "{error}"
    );
}
