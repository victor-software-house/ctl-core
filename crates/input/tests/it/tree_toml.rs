//! The TOML tree: spans, styles, canonical scalar text and source order.

use ctl_input::format::TOML;
use ctl_input::tree::{Node, NodeBody, ScalarStyle, ScalarSyntax};
use indoc::{formatdoc, indoc};
use rstest::rstest;

use crate::common::{elements, entries, get, read, scalar_text, source};

fn style(node: &Node) -> ScalarStyle {
    let NodeBody::Scalar(scalar) = node.body() else {
        panic!("not a scalar");
    };
    scalar.style()
}

const STRING_KINDS: &str = indoc! {r#"
    basic = "a\tb"
    literal = 'c:\d'
    multi = """
    two
    lines"""
    raw = '''
    raw lines'''
"#};

const MULTI_VALUE: &str = indoc! {"
    two
    lines"};

const MULTI_SPELLED: &str = indoc! {r#"
    """
    two
    lines""""#};

const RAW_SPELLED: &str = indoc! {"
    '''
    raw lines'''"};

#[rstest]
#[case::basic("basic", "a\tb", ScalarStyle::DoubleQuoted, r#""a\tb""#)]
#[case::literal("literal", "c:\\d", ScalarStyle::SingleQuoted, r"'c:\d'")]
#[case::multi("multi", MULTI_VALUE, ScalarStyle::MultilineBasic, MULTI_SPELLED)]
#[case::raw("raw", "raw lines", ScalarStyle::MultilineLiteral, RAW_SPELLED)]
fn the_four_kinds_of_string_keep_their_source_and_style(
    #[case] key: &str,
    #[case] processed: &str,
    #[case] written: ScalarStyle,
    #[case] spelled: &str,
) {
    let root = read(&TOML, STRING_KINDS);
    let node = get(&root, key);
    assert_eq!(scalar_text(node), processed, "{key}");
    assert_eq!(style(node), written, "{key}");
    assert_eq!(source(STRING_KINDS, node), spelled, "{key}");
}

const PLAIN_SCALARS: &str = indoc! {"
    hex = 0xFF
    octal = 0o17
    binary = 0b101
    decimal = 1_000
    negative = -5
    float = 3.14
    exponent = 1e3
    infinite = inf
    yes = true
    when = 1979-05-27T07:32:00Z
"};

#[rstest]
#[case::hex("hex", "255", "0xFF")]
#[case::octal("octal", "15", "0o17")]
#[case::binary("binary", "5", "0b101")]
#[case::decimal("decimal", "1000", "1_000")]
#[case::negative("negative", "-5", "-5")]
#[case::float("float", "3.14", "3.14")]
#[case::exponent("exponent", "1e3", "1e3")]
#[case::infinite("infinite", "inf", "inf")]
#[case::yes("yes", "true", "true")]
#[case::when("when", "1979-05-27T07:32:00Z", "1979-05-27T07:32:00Z")]
fn numbers_are_canonical_decimal_text_and_plain(
    #[case] key: &str,
    #[case] processed: &str,
    #[case] spelled: &str,
) {
    let root = read(&TOML, PLAIN_SCALARS);
    let node = get(&root, key);
    assert_eq!(scalar_text(node), processed, "{key}");
    assert_eq!(style(node), ScalarStyle::Plain, "{key}");
    assert_eq!(source(PLAIN_SCALARS, node), spelled, "{key}");
}

#[test]
fn entries_keep_the_order_written_and_keys_keep_their_style() {
    let text = indoc! {r#"
        zebra = 1
        "quoted.key" = 2
        'literal key' = 3
        apple = 4
    "#};
    let root = read(&TOML, text);
    let keys: Vec<_> = entries(&root)
        .iter()
        .map(|(key, _)| (scalar_text(key), style(key), source(text, key)))
        .collect();
    assert_eq!(
        keys,
        [
            ("zebra", ScalarStyle::Plain, "zebra"),
            ("quoted.key", ScalarStyle::DoubleQuoted, r#""quoted.key""#),
            ("literal key", ScalarStyle::SingleQuoted, "'literal key'"),
            ("apple", ScalarStyle::Plain, "apple"),
        ]
    );
}

#[test]
fn tables_arrays_of_tables_inline_tables_and_dotted_keys_nest() {
    let text = indoc! {r#"
        a.b.c = 1
        point = { x = 1, y = 2 }
        tags = ["x", "y"]
    
        [server]
        port = 8080
    
        [[products]]
        name = "a"
    
        [[products]]
        name = "b"
    "#};
    let root = read(&TOML, text);
    assert_eq!(source(text, get(get(get(&root, "a"), "b"), "c")), "1");
    let point = get(&root, "point");
    assert_eq!(source(text, point), "{ x = 1, y = 2 }");
    assert_eq!(source(text, get(point, "y")), "2");
    let tags: Vec<_> = elements(get(&root, "tags"))
        .iter()
        .map(scalar_text)
        .collect();
    assert_eq!(tags, ["x", "y"]);
    assert_eq!(source(text, get(get(&root, "server"), "port")), "8080");
    let products = elements(get(&root, "products"));
    let names: Vec<_> = products
        .iter()
        .map(|table| scalar_text(get(table, "name")))
        .collect();
    assert_eq!(names, ["a", "b"]);
    assert!(root.used_at().is_none() && root.tag().is_none());
}

#[test]
fn spans_are_bytes_so_multi_byte_text_is_sliced_whole() {
    let text = indoc! {r#"
        "名前" = "é"
        "🔑" = '名前'
    "#};
    let root = read(&TOML, text);
    let seen: Vec<_> = entries(&root)
        .iter()
        .map(|(key, node)| {
            (
                (scalar_text(key), source(text, key)),
                (scalar_text(node), source(text, node)),
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            (("名前", r#""名前""#), ("é", r#""é""#)),
            (("🔑", r#""🔑""#), ("名前", "'名前'")),
        ]
    );
}

const TYPED_SCALARS: &str = indoc! {r#"
    text = "8"
    integer = 8
    float = 8.5
    boolean = true
    when = 1979-05-27
"#};

#[rstest]
#[case::text("text", ScalarSyntax::Text)]
#[case::integer("integer", ScalarSyntax::Integer)]
#[case::float("float", ScalarSyntax::Float)]
#[case::boolean("boolean", ScalarSyntax::Boolean)]
#[case::when("when", ScalarSyntax::Datetime)]
fn every_scalar_and_key_carries_the_type_its_syntax_gave_it(
    #[case] key: &str,
    #[case] syntax: ScalarSyntax,
) {
    let root = read(&TOML, TYPED_SCALARS);
    let (key_node, value_node) = entries(&root)
        .iter()
        .find(|(name, _)| scalar_text(name) == key)
        .unwrap_or_else(|| panic!("no key {key}"));
    assert_eq!(syntax_of(value_node), Some(syntax), "{key}");
    assert_eq!(syntax_of(key_node), Some(ScalarSyntax::Text), "{key}");
}

#[test]
fn an_integer_is_canonical_decimal_text_past_the_signed_range() {
    let text = formatdoc! {
        "
            unsigned = 2{}
            hex = 0x{}
            beyond = 1{}
            beyond_hex = 0x1{}
        ",
        "0".repeat(38),
        "F".repeat(32),
        "0".repeat(40),
        "0".repeat(32),
    };
    let root = read(&TOML, &text);
    assert_eq!(
        scalar_text(get(&root, "unsigned")),
        format!("2{}", "0".repeat(38))
    );
    assert_eq!(scalar_text(get(&root, "hex")), u128::MAX.to_string());
    assert_eq!(
        scalar_text(get(&root, "beyond")),
        format!("1{}", "0".repeat(40))
    );
    assert_eq!(
        scalar_text(get(&root, "beyond_hex")),
        format!("0x1{}", "0".repeat(32)),
        "past a u128 the written digits keep their radix prefix"
    );
}

fn syntax_of(node: &Node) -> Option<ScalarSyntax> {
    let NodeBody::Scalar(scalar) = node.body() else {
        panic!("not a scalar");
    };
    scalar.syntax()
}
