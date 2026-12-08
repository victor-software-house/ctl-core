//! TOML scalars resolve by how they are written, as the `toml` crate reads a
//! field: a string fills only a string field, and a number only a number.

use ctl_input::format::{Format, Mismatch, Resolved, TOML, Wanted};
use ctl_input::tree::{NodeBody, Scalar, Tag};
use indoc::indoc;
use rstest::rstest;

use crate::common::{borrowed, entries, get, read, scalar_text};

/// The scalar the TOML text `line` writes as `value`.
fn scalar(line: &str) -> Scalar {
    let root = read(&TOML, line);
    let NodeBody::Scalar(scalar) = get(&root, "value").body() else {
        panic!("not a scalar");
    };
    scalar.clone()
}

fn resolve(scalar: &Scalar, wanted: Wanted) -> Result<Resolved<'_>, Mismatch> {
    TOML.resolve(scalar, None, wanted)
}

#[rstest]
#[case::basic(r#"value = "8080""#)]
#[case::literal("value = '8080'")]
#[case::multiline_basic(r#"value = """8080""""#)]
#[case::multiline_literal("value = '''8080'''")]
fn a_quoted_string_fills_only_a_string_field(
    #[case] line: &str,
    #[values(Wanted::Int, Wanted::Float, Wanted::Bool, Wanted::Null)] refused: Wanted,
) {
    let found = scalar(line);
    assert_eq!(resolve(&found, Wanted::Str), Ok(borrowed("8080")), "{line}");
    assert_eq!(resolve(&found, Wanted::Any), Ok(borrowed("8080")), "{line}");
    assert_eq!(
        resolve(&found, refused),
        Err(Mismatch::new(refused)),
        "{line}"
    );
}

#[test]
fn a_quoted_boolean_is_a_string() {
    let found = scalar(r#"value = "true""#);
    assert_eq!(
        resolve(&found, Wanted::Bool),
        Err(Mismatch::new(Wanted::Bool))
    );
}

#[rstest]
fn a_boolean_fills_a_bool_field_only(
    #[values(Wanted::Int, Wanted::Float, Wanted::Str, Wanted::Null)] refused: Wanted,
) {
    let found = scalar("value = false");
    assert_eq!(resolve(&found, Wanted::Bool), Ok(Resolved::Bool(false)));
    assert_eq!(resolve(&found, Wanted::Any), Ok(Resolved::Bool(false)));
    assert_eq!(resolve(&found, refused), Err(Mismatch::new(refused)));
}

#[rstest]
#[case::decimal("value = 8080", 8080)]
#[case::hex("value = 0xFF", 255)]
#[case::octal("value = 0o17", 15)]
#[case::binary("value = 0b101", 5)]
#[case::underscored("value = 1_000", 1000)]
#[case::negative("value = -5", -5)]
fn an_integer_fills_an_integer_or_a_float_field(
    #[case] line: &str,
    #[case] number: i128,
    #[values(Wanted::Bool, Wanted::Str, Wanted::Null)] refused: Wanted,
) {
    let found = scalar(line);
    assert_eq!(
        resolve(&found, Wanted::Int),
        Ok(Resolved::Int(number)),
        "{line}"
    );
    assert_eq!(
        resolve(&found, Wanted::Any),
        Ok(Resolved::Int(number)),
        "{line}"
    );
    assert!(
        matches!(resolve(&found, Wanted::Float), Ok(Resolved::Float(_))),
        "{line}"
    );
    assert_eq!(
        resolve(&found, refused),
        Err(Mismatch::new(refused)),
        "{line}"
    );
}

#[rstest]
#[case::decimal("value = 2.5", 2.5)]
#[case::exponent("value = 1e3", 1000.0)]
#[case::positive_inf("value = inf", f64::INFINITY)]
#[case::negative_inf("value = -inf", f64::NEG_INFINITY)]
fn a_float_fills_a_float_field_and_not_an_integer_field(#[case] line: &str, #[case] number: f64) {
    let found = scalar(line);
    assert_eq!(
        resolve(&found, Wanted::Float),
        Ok(Resolved::Float(number)),
        "{line}"
    );
    assert_eq!(
        resolve(&found, Wanted::Any),
        Ok(Resolved::Float(number)),
        "{line}"
    );
    assert_eq!(
        resolve(&found, Wanted::Int),
        Err(Mismatch::new(Wanted::Int)),
        "{line}"
    );
}

#[test]
fn nan_fills_a_float_field() {
    let not_a_number = scalar("value = nan");
    assert!(matches!(
        resolve(&not_a_number, Wanted::Float),
        Ok(Resolved::Float(number)) if number.is_nan()
    ));
}

#[rstest]
#[case::offset_datetime("1979-05-27T07:32:00Z")]
#[case::local_date("1979-05-27")]
#[case::local_time("07:32:00")]
fn a_datetime_fills_a_string_field_as_its_text(#[case] text: &str) {
    let found = scalar(&format!("value = {text}"));
    assert_eq!(resolve(&found, Wanted::Str), Ok(borrowed(text)), "{text}");
    assert_eq!(resolve(&found, Wanted::Any), Ok(borrowed(text)), "{text}");
    assert_eq!(
        resolve(&found, Wanted::Int),
        Err(Mismatch::new(Wanted::Int)),
        "{text}"
    );
}

const NON_NULL_SCALARS: &str = indoc! {r#"
    a = "null"
    b = 0
    c = false
"#};

#[rstest]
#[case::string("a")]
#[case::integer("b")]
#[case::boolean("c")]
fn no_scalar_fills_a_null_field(#[case] key: &str) {
    let root = read(&TOML, NON_NULL_SCALARS);
    let NodeBody::Scalar(found) = get(&root, key).body() else {
        panic!("not a scalar");
    };
    assert_eq!(
        resolve(found, Wanted::Null),
        Err(Mismatch::new(Wanted::Null)),
        "{key}"
    );
}

#[test]
fn the_tag_is_ignored() {
    let found = scalar("value = 1");
    let tag = Tag::new("!override");
    assert_eq!(
        TOML.resolve(&found, Some(&tag), Wanted::Int),
        Ok(Resolved::Int(1))
    );
}

#[rstest]
#[case::decimal(format!("value = 2{}", "0".repeat(38)), 2 * 10_u128.pow(38))]
#[case::hex(format!("value = 0x{}", "F".repeat(32)), u128::MAX)]
fn an_integer_past_the_signed_range_is_unsigned(
    #[case]
    #[by_ref]
    line: &str,
    #[case] number: u128,
    #[values(Wanted::Any, Wanted::Int)] wanted: Wanted,
) {
    let found = scalar(line);
    assert_eq!(resolve(&found, wanted), Ok(Resolved::Uint(number)));
}

#[rstest]
#[case::decimal(format!("value = 1{}", "0".repeat(40)))]
#[case::hex(format!("value = 0x1{}", "0".repeat(32)))]
fn an_integer_no_unsigned_integer_holds_is_a_mismatch_for_every_target(
    #[case]
    #[by_ref]
    line: &str,
    #[values(Wanted::Any, Wanted::Int, Wanted::Float)] wanted: Wanted,
) {
    let found = scalar(line);
    assert_eq!(
        resolve(&found, wanted),
        Err(Mismatch::new(wanted)),
        "{found:?}"
    );
}

#[rstest]
fn a_float_that_overflows_to_infinity_without_spelling_it_is_a_mismatch(
    #[values(
        Wanted::Any,
        Wanted::Bool,
        Wanted::Int,
        Wanted::Float,
        Wanted::Str,
        Wanted::Null
    )]
    wanted: Wanted,
) {
    let found = scalar("value = 1e400");
    assert_eq!(resolve(&found, wanted), Err(Mismatch::new(wanted)));
}

const BARE_KEYS: &str = indoc! {"
    80 = 1
    true = 2
    inf = 3
    nan = 4
"};

#[rstest]
#[case::digits("80")]
#[case::boolean("true")]
#[case::infinity("inf")]
#[case::nan("nan")]
fn a_bare_key_is_text_whatever_it_spells(
    #[case] expected_key: &str,
    #[values(Wanted::Int, Wanted::Float, Wanted::Bool)] refused: Wanted,
) {
    let root = read(&TOML, BARE_KEYS);
    let keys = entries(&root);
    assert_eq!(keys.len(), 4);
    let (key, _) = keys
        .iter()
        .find(|(name, _)| scalar_text(name) == expected_key)
        .unwrap_or_else(|| panic!("no key {expected_key}"));
    let NodeBody::Scalar(found) = key.body() else {
        panic!("not a scalar");
    };
    assert_eq!(
        resolve(found, Wanted::Str),
        Ok(borrowed(found.text())),
        "{found:?}"
    );
    assert_eq!(
        resolve(found, Wanted::Any),
        Ok(borrowed(found.text())),
        "{found:?}"
    );
    assert_eq!(
        resolve(found, refused),
        Err(Mismatch::new(refused)),
        "{found:?}"
    );
}
