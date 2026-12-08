use indoc::{formatdoc, indoc};
use kdl::{KdlDocument, KdlValue};

use super::{Document, Node, Value, is_identifier, raw_hashes};

/// KDL 2.0.0's Whitespace table, as inclusive ranges.
const WHITESPACE: &[(char, char)] = &[
    ('\t', '\t'),
    (' ', ' '),
    ('\u{a0}', '\u{a0}'),
    ('\u{1680}', '\u{1680}'),
    ('\u{2000}', '\u{200a}'),
    ('\u{202f}', '\u{202f}'),
    ('\u{205f}', '\u{205f}'),
    ('\u{3000}', '\u{3000}'),
];

/// LF, the one Newline a raw multi-line string holds literally.
const LINE_FEED: &[(char, char)] = &[('\n', '\n')];

/// KDL 2.0.0's Newline table but LF, which breaks lines and is the one
/// Newline a raw multi-line string holds.
const NEWLINE: &[(char, char)] = &[
    ('\r', '\r'),
    ('\u{85}', '\u{85}'),
    ('\u{b}', '\u{c}'),
    ('\u{2028}', '\u{2029}'),
];

/// KDL 2.0.0's Disallowed Literal Code Points table, as inclusive ranges.
/// A `char` is never a surrogate, so the surrogate range is left out.
const DISALLOWED: &[(char, char)] = &[
    ('\0', '\u{8}'),
    ('\u{e}', '\u{1f}'),
    ('\u{7f}', '\u{7f}'),
    ('\u{200e}', '\u{200f}'),
    ('\u{202a}', '\u{202e}'),
    ('\u{2066}', '\u{2069}'),
    ('\u{feff}', '\u{feff}'),
];

fn render(node: Node) -> String {
    Document(vec![node]).to_string()
}

/// Every member of `ranges`, and the code point on each side of each
/// range.
fn members_and_neighbours(ranges: &[(char, char)]) -> Vec<char> {
    ranges
        .iter()
        .flat_map(|&(first, last)| {
            let before = u32::from(first).checked_sub(1).and_then(char::from_u32);
            let after = char::from_u32(u32::from(last) + 1);
            before.into_iter().chain(first..=last).chain(after)
        })
        .collect()
}

fn is_listed(ranges: &[(char, char)], c: char) -> bool {
    ranges
        .iter()
        .any(|&(first, last)| (first..=last).contains(&c))
}

/// A Newline but LF, or a disallowed literal code point.
fn is_forbidden_literal(c: char) -> bool {
    is_listed(NEWLINE, c) || is_listed(DISALLOWED, c)
}

#[test]
fn every_listed_code_point_and_its_neighbours_read_back() {
    let tables = [WHITESPACE, LINE_FEED, NEWLINE, DISALLOWED];
    for c in tables.into_iter().flat_map(members_and_neighbours) {
        let text = format!("a{c}b");
        let mut node = Node::new("n");
        node.arg(Value::Text(text.clone()));
        node.prop("word", Value::Word(text.clone()));
        node.prop("text", Value::Text(text.clone()));
        let spec = render(node);
        let code = u32::from(c);
        assert!(
            !spec.chars().any(is_forbidden_literal),
            "U+{code:04X} is written literally: {spec:?}"
        );
        let document = KdlDocument::parse_v2(&spec)
            .unwrap_or_else(|error| panic!("U+{code:04X}: {error:?} in {spec:?}"));
        let node = document.get("n").expect("the node reads back");
        assert_eq!(
            node.get("word").and_then(KdlValue::as_string),
            Some(text.as_str()),
            "U+{code:04X} word: {spec:?}"
        );
        assert_eq!(
            node.get("text").and_then(KdlValue::as_string),
            Some(text.as_str()),
            "U+{code:04X} text: {spec:?}"
        );
        let read = node.get(0).and_then(KdlValue::as_string);
        assert_eq!(read, Some(text.as_str()), "U+{code:04X} argument: {spec:?}");
    }
}

#[rstest::rstest]
#[case::single_letter("a")]
#[case::short_flag("-x")]
#[case::long_flag("--x")]
#[case::dash("-")]
#[case::dot(".")]
#[case::dash_dot("-.")]
#[case::dash_dot_letter("-.x")]
#[case::apostrophe("'")]
#[case::placeholder_ellipsis("<x>…")]
#[case::comma_pair("a,b")]
fn bare_identifier_stays_unquoted(#[case] bare: &str) {
    assert!(is_identifier(bare), "{bare:?} should be bare");
}

#[rstest::rstest]
#[case::empty("")]
#[case::integer("1")]
#[case::negative_int("-1")]
#[case::positive_int("+1")]
#[case::leading_dot_float(".5")]
#[case::negative_dot_float("-.5")]
#[case::positive_dot_float("+.5")]
#[case::keyword_true("true")]
#[case::keyword_neg_inf("-inf")]
#[case::keyword_nan("nan")]
#[case::hash_keyword("#true")]
#[case::contains_space("a b")]
#[case::contains_equals("a=b")]
#[case::contains_del("a\u{7f}b")]
#[case::contains_line_sep("a\u{2028}b")]
#[case::open_brace("{")]
fn non_identifier_requires_quoting(#[case] quoted: &str) {
    assert!(!is_identifier(quoted), "{quoted:?} should be quoted");
}

#[test]
#[expect(
    clippy::needless_raw_string_hashes,
    reason = "raw string holds four quotes before a hash; clippy miscounts even quote runs inside indoc!"
)]
fn raw_hashes_count_overlapping_quotes() {
    assert_eq!(raw_hashes("plain"), 1);
    assert_eq!(
        raw_hashes(indoc! {r##"
            x
            """#
            y"##}),
        2
    );
    assert_eq!(
        raw_hashes(indoc! {r##"
            x
            """"#
            y"##}),
        2
    );
    assert_eq!(
        raw_hashes(indoc! {r###"
            x
            """##
            y"###}),
        3
    );
}

#[test]
fn text_takes_the_form_that_reads_back() {
    let mut node = Node::new("n");
    node.arg(Value::Text("-x".to_owned()));
    node.prop("dash", Value::Text("-x".to_owned()));
    node.prop("line", Value::Text("a\u{2028}b".to_owned()));
    let blank = formatdoc! {"
        a
        {spaces}
        b",
        spaces = "  ",
    };
    node.prop("blank", Value::Text(blank));
    let expected = indoc! {r#"
        n "-x" dash=-x line="a\u{2028}b" blank="a\n  \nb"
    "#};
    assert_eq!(render(node), expected);
}

#[test]
fn children_indent_and_raw_text_does_not() {
    let mut child = Node::new("long_help");
    let text = indoc! {"
        a
        b"};
    child.arg(Value::Text(text.to_owned()));
    let mut node = Node::new("flag");
    node.arg(Value::Word("--x".to_owned()));
    node.enable([("hide", true), ("global", false)]);
    node.child(child);
    let expected = indoc! {r##"
        flag --x hide=#true {
            long_help #"""
        a
        b
        """#
        }
    "##};
    assert_eq!(render(node), expected);
}
