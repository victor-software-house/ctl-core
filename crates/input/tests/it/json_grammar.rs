//! The strict RFC 8259 grammar: each rule has a text that breaks it, the words
//! of the problem, and the bytes it sits at.

use ctl_input::Limits;
use ctl_input::format::{Fault, Format, JSON, Reading, Refusal};
use indoc::{formatdoc, indoc};
use rstest::rstest;

use crate::common::{elements, scalar_text};

fn refuse(text: &str) -> Refusal {
    match JSON.read(text, &Limits::NONE, Reading::Strict) {
        Ok(tree) => panic!("read {text:?} as {:?}", tree.body()),
        Err(refusal) => refusal,
    }
}

/// The words of the syntax error `text` gets, and the bytes it sits at.
fn syntax(text: &str) -> (String, String) {
    let refusal = refuse(text);
    let Fault::Syntax { detail } = refusal.fault() else {
        panic!("{text:?} gave {:?}", refusal.fault());
    };
    let span = refusal
        .span()
        .unwrap_or_else(|| panic!("{refusal} has no span"));
    (detail.clone(), text[span].to_owned())
}

fn assert_refused(text: &str, detail: &str, at: &str) {
    assert_eq!(syntax(text), (detail.to_owned(), at.to_owned()), "{text:?}");
}

#[rstest]
#[case::empty("", "")]
#[case::unclosed_array("[", "")]
#[case::leading_comma("[,1]", ",")]
#[case::trailing_comma("[1,]", "]")]
#[case::mismatched_brace("[}", "}")]
#[case::array_colon("[:]", ":")]
#[case::missing_object_value(r#"{"a":}"#, "}")]
#[case::object_comma_value(r#"{"a":,}"#, ",")]
#[case::double_colon(r#"{"a"::1}"#, ":")]
#[case::object_closing_bracket(r#"{"a": 1, "b": ]}"#, "]")]
fn a_value_is_expected_where_none_was_written(#[case] text: &str, #[case] at: &str) {
    assert_refused(text, "expected a value", at);
}

#[test]
fn whitespace_only_text_expects_a_value() {
    let text = formatdoc! {
        "
            {}
            {}",
        "  ",
        " ",
    };
    assert_refused(&text, "expected a value", "");
}

#[rstest]
#[case::unclosed_array("[1", "expected `,` or `]`", "")]
#[case::missing_array_comma("[1 2]", "expected `,` or `]`", "2")]
#[case::array_closed_by_brace("[1}", "expected `,` or `]`", "}")]
#[case::unclosed_object(r#"{"a": 1"#, "expected `,` or `}`", "")]
#[case::missing_object_comma(r#"{"a": 1 "b": 2}"#, "expected `,` or `}`", r#""b""#)]
#[case::object_closed_by_bracket(r#"{"a": 1]"#, "expected `,` or `}`", "]")]
fn a_container_that_is_not_closed_says_how_it_could_go_on(
    #[case] text: &str,
    #[case] detail: &str,
    #[case] at: &str,
) {
    assert_refused(text, detail, at);
}

#[rstest]
#[case::unclosed_object("{", "")]
#[case::number_key("{1: 2}", "1")]
#[case::bare_key("{a: 1}", "a")]
#[case::single_quoted_key("{'a': 1}", "'")]
#[case::boolean_key("{true: 1}", "true")]
#[case::trailing_comma(r#"{"a": 1,}"#, "}")]
#[case::second_key_number(r#"{"a": 1, 2: 3}"#, "2")]
#[case::leading_comma("{,}", ",")]
fn a_key_is_a_string_in_double_quotes(#[case] text: &str, #[case] at: &str) {
    assert_refused(text, "expected a key in double quotes", at);
}

#[rstest]
#[case::eof_after_key(r#"{"a""#, "")]
#[case::missing_colon(r#"{"a" 1}"#, "1")]
#[case::comma_after_key(r#"{"a", "b": 1}"#, ",")]
fn a_key_is_followed_by_a_colon(#[case] text: &str, #[case] at: &str) {
    assert_refused(text, "expected `:`", at);
}

const INLINE_LINE_COMMENT: &str = indoc! {r#"
    {"a": 1 // x
    }"#};

const LEADING_LINE_COMMENT: &str = indoc! {"
    // x
    []"};

#[rstest]
#[case::inline_line_comment(INLINE_LINE_COMMENT, "expected `,` or `}`", "/")]
#[case::block_comment("[1 /* x */]", "expected `,` or `]`", "/")]
#[case::leading_line_comment(LEADING_LINE_COMMENT, "expected a value", "/")]
#[case::single_quoted_string("['a']", "expected a value", "'")]
fn a_comment_a_trailing_comma_and_single_quotes_are_refused(
    #[case] text: &str,
    #[case] detail: &str,
    #[case] at: &str,
) {
    assert_refused(text, detail, at);
}

const TRAILING_IDENTIFIER_AFTER_NEWLINES: &str = indoc! {"
    {}

     x"};

#[rstest]
#[case::two_objects("{} {}", "{")]
#[case::number_after_array("[1] 2", "2")]
#[case::two_numbers("1 2", "2")]
#[case::two_strings(r#""a""b""#, r#"""#)]
#[case::trailing_comma_after_null("null,", ",")]
#[case::extra_closing_bracket("[]]", "]")]
#[case::trailing_identifier_after_newlines(TRAILING_IDENTIFIER_AFTER_NEWLINES, "x")]
fn the_text_holds_one_root(#[case] text: &str, #[case] at: &str) {
    assert_refused(text, "text after the value", at);
}

#[rstest]
#[case::vertical_tab('\u{b}')]
#[case::form_feed('\u{c}')]
#[case::no_break_space('\u{a0}')]
#[case::word_joiner('\u{2060}')]
#[case::em_space('\u{2003}')]
#[case::next_line('\u{85}')]
fn only_four_characters_are_whitespace(#[case] character: char) {
    let text = format!("[{character}]");
    assert_eq!(
        syntax(&text),
        ("expected a value".to_owned(), character.to_string()),
    );
}

#[rstest]
#[case::leading_zero("[01]", "number `01` is not valid JSON", "01")]
#[case::negative_leading_zero("[-01]", "number `-01` is not valid JSON", "-01")]
#[case::double_zero("[00]", "number `00` is not valid JSON", "00")]
#[case::lone_minus("[-]", "number `-` is not valid JSON", "-")]
#[case::trailing_dot("[1.]", "number `1.` is not valid JSON", "1.")]
#[case::dot_then_exponent("[2.e3]", "number `2.e3` is not valid JSON", "2.e3")]
#[case::empty_exponent("[1e]", "number `1e` is not valid JSON", "1e")]
#[case::signed_empty_exponent("[1e+]", "number `1e+` is not valid JSON", "1e+")]
#[case::two_dots("[1.5.2]", "number `1.5.2` is not valid JSON", "1.5.2")]
#[case::minus_in_middle("[1-2]", "number `1-2` is not valid JSON", "1-2")]
#[case::negative_infinity("[-Infinity]", "number `-` is not valid JSON", "-")]
#[case::object_leading_zero(r#"{"port": 08080}"#, "number `08080` is not valid JSON", "08080")]
#[case::leading_dot(".5", "expected a value", ".")]
#[case::leading_plus("[+1]", "expected a value", "+")]
#[case::infinity("[Infinity]", "expected a value", "Infinity")]
#[case::nan("[NaN]", "expected a value", "NaN")]
#[case::hex_number("[0x1F]", "expected `,` or `]`", "x1F")]
fn a_number_follows_the_rfc_grammar(#[case] text: &str, #[case] detail: &str, #[case] at: &str) {
    assert_refused(text, detail, at);
}

#[rstest]
#[case::capitalized_true("[True]", "True")]
#[case::uppercase_null("[NULL]", "NULL")]
#[case::truncated_null("[nul]", "nul")]
#[case::extra_char_true("[truee]", "truee")]
#[case::extra_char_null("[nullx]", "nullx")]
#[case::digit_after_true("[true1]", "true1")]
#[case::merged_booleans("[truefalse]", "truefalse")]
#[case::undefined("[undefined]", "undefined")]
fn a_literal_is_lower_case_and_ends_at_a_delimiter(#[case] text: &str, #[case] at: &str) {
    assert_refused(text, "expected a value", at);
}

const RAW_NEWLINE_STRING: &str = indoc! {r#"
    ["a
    b"]"#};

#[rstest]
#[case::unclosed_root_string(r#""abc"#, "a string is not closed", r#""abc"#)]
#[case::unclosed_array_string(r#"["abc"#, "a string is not closed", r#""abc"#)]
#[case::unclosed_trailing_backslash("\"abc\\", "a string is not closed", "\"abc\\")]
#[case::raw_tab("[\"a\tb\"]", "control character U+0009 must be escaped", "\t")]
#[case::raw_newline(RAW_NEWLINE_STRING, "control character U+000A must be escaped", "\n")]
#[case::raw_carriage_return("[\"a\rb\"]", "control character U+000D must be escaped", "\r")]
#[case::raw_nul("[\"a\u{0}b\"]", "control character U+0000 must be escaped", "\u{0}")]
#[case::raw_unit_separator("[\"a\u{1f}b\"]", "control character U+001F must be escaped", "\u{1f}")]
#[case::raw_soh_in_key("{\"a\u{1}\": 1}", "control character U+0001 must be escaped", "\u{1}")]
fn a_string_is_closed_and_holds_no_raw_control_character(
    #[case] text: &str,
    #[case] detail: &str,
    #[case] at: &str,
) {
    assert_refused(text, detail, at);
}

#[rstest]
#[case::unknown_q("[\"\\q\"]", "unknown escape `\\q`", "\\q")]
#[case::single_quote("[\"\\'\"]", "unknown escape `\\'`", "\\'")]
#[case::hex_escape("[\"\\x41\"]", "unknown escape `\\x`", "\\x")]
#[case::non_ascii_escape("[\"\\é\"]", "unknown escape `\\é`", "\\é")]
#[case::non_hex_unicode("[\"\\u12g4\"]", "unknown escape `\\u12g`", "\\u12g")]
#[case::empty_unicode("[\"\\u\"]", "unknown escape `\\u\"`", "\\u\"")]
#[case::short_unicode("[\"\\u12\"]", "unknown escape `\\u12\"`", "\\u12\"")]
fn a_string_takes_only_the_escapes_the_rfc_lists(
    #[case] text: &str,
    #[case] detail: &str,
    #[case] at: &str,
) {
    assert_refused(text, detail, at);
}

#[rstest]
#[case::lone_high_lower("[\"\\ud800\"]", "\\ud800")]
#[case::lone_high_upper("[\"\\uDBFF\"]", "\\uDBFF")]
#[case::lone_low("[\"\\udc00\"]", "\\udc00")]
#[case::inverted_pair("[\"\\udfff\\ud800\"]", "\\udfff")]
#[case::high_then_bmp("[\"\\ud800\\u0041\"]", "\\ud800")]
#[case::high_then_char("[\"\\ud800x\"]", "\\ud800")]
#[case::high_then_high("[\"\\ud800\\ud800\"]", "\\ud800")]
#[case::lone_low_in_key("{\"\\udc00\": 1}", "\\udc00")]
fn a_lone_or_inverted_surrogate_escape_is_refused(#[case] text: &str, #[case] escape: &str) {
    let detail = format!("escape `{escape}` is half of a surrogate pair");
    assert_refused(text, &detail, escape);
}

#[test]
fn a_surrogate_pair_and_a_nul_escape_are_decoded() {
    let text = "[\"\\ud83d\\ude00\", \"\\u0000\"]";
    let root = JSON
        .read(text, &Limits::NONE, Reading::Strict)
        .unwrap_or_else(|refusal| panic!("{refusal}"));
    let values: Vec<_> = elements(&root).iter().map(scalar_text).collect();
    assert_eq!(values, ["\u{1f600}", "\u{0}"]);
}

#[rstest]
#[case::trailing_comma("[1,]")]
#[case::missing_colon(r#"{"a" 1}"#)]
#[case::leading_zero("[01]")]
#[case::unknown_escape("[\"\\q\"]")]
#[case::trailing_token("{} 1")]
#[case::empty("")]
fn a_syntax_error_has_no_parser_name_in_its_words(
    #[case] text: &str,
    #[values("serde", "json_scanner", "expected value at", "EOF while")] parser: &str,
) {
    let words = refuse(text).to_string();
    assert!(!words.contains(parser), "{words}");
}

#[test]
fn nesting_past_max_depth_is_refused_at_the_array_that_opens_it() {
    let limits = Limits {
        max_depth: Some(8),
        ..Limits::NONE
    };
    let nine = format!("{}{}", "[".repeat(9), "]".repeat(9));
    let refusal = JSON.read(&nine, &limits, Reading::Strict).unwrap_err();
    assert_eq!(refusal.span(), Some(8..9));
    assert!(
        matches!(refusal.fault(), Fault::Limit { name: "max_depth", limit, raise: _ } if limit == "8"),
        "{:?}",
        refusal.fault()
    );
    let eight = format!("{}{}", "[".repeat(8), "]".repeat(8));
    JSON.read(&eight, &limits, Reading::Strict).unwrap();
}

#[test]
fn the_root_container_is_the_first_level_and_an_object_counts_as_one() {
    let limits = Limits {
        max_depth: Some(2),
        ..Limits::NONE
    };
    JSON.read(r#"{"a": []}"#, &limits, Reading::Strict).unwrap();
    let refusal = JSON
        .read(r#"{"a": [{}]}"#, &limits, Reading::Strict)
        .unwrap_err();
    assert_eq!(refusal.span(), Some(7..8));
    assert!(matches!(
        refusal.fault(),
        Fault::Limit {
            name: "max_depth",
            limit: _,
            raise: _,
        }
    ));
}

#[test]
fn a_text_past_max_nodes_is_refused_at_the_node_that_goes_past_it() {
    let limits = Limits {
        max_nodes: Some(3),
        ..Limits::NONE
    };
    JSON.read("[1, 2]", &limits, Reading::Strict).unwrap();
    let refusal = JSON
        .read("[1, 2, 3]", &limits, Reading::Strict)
        .unwrap_err();
    assert_eq!(refusal.span(), Some(7..8));
    assert!(
        matches!(refusal.fault(), Fault::Limit { name: "max_nodes", limit, raise: _ } if limit == "3"),
        "{:?}",
        refusal.fault()
    );
    let two = Limits {
        max_nodes: Some(2),
        ..Limits::NONE
    };
    let objects = JSON.read(r#"{"a": [], "b": {}}"#, &two, Reading::Strict);
    assert_eq!(objects.unwrap_err().span(), Some(15..16));
}

#[test]
fn a_text_past_max_reader_input_bytes_is_refused_before_the_first_token() {
    let limits = Limits {
        max_reader_input_bytes: Some(4),
        ..Limits::NONE
    };
    JSON.read("[1,2]", &Limits::NONE, Reading::Strict).unwrap();
    let refusal = JSON.read("[1,2]", &limits, Reading::Strict).unwrap_err();
    assert_eq!(refusal.span(), None);
    assert!(matches!(
        refusal.fault(),
        Fault::Limit {
            name: "max_reader_input_bytes",
            limit: _,
            raise: _,
        }
    ));
    // The text breaks the grammar too, and the size is what the read names.
    let broken = JSON.read("[,,,,]", &limits, Reading::Strict).unwrap_err();
    assert!(matches!(
        broken.fault(),
        Fault::Limit {
            name: _,
            limit: _,
            raise: _,
        }
    ));
}

#[test]
fn a_limit_the_text_hits_before_a_syntax_error_wins() {
    let limits = Limits {
        max_depth: Some(1),
        ..Limits::NONE
    };
    let refusal = JSON.read("[[,", &limits, Reading::Strict).unwrap_err();
    assert!(matches!(
        refusal.fault(),
        Fault::Limit {
            name: "max_depth",
            limit: _,
            raise: _,
        }
    ));
}
