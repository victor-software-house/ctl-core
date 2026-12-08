use indoc::indoc;

use super::*;

fn plain(span: Range<usize>, value: &str) -> Node {
    Node::scalar(span, Scalar::new(value, ScalarStyle::Plain))
}

/// `a: [x, y]` as a format would build it.
fn tree() -> Node {
    let list = Node::sequence(3..9, vec![plain(4..5, "x"), plain(7..8, "y")]);
    Node::mapping(0..9, vec![(plain(0..1, "a"), list)])
}

#[test]
fn a_path_gives_its_value_or_its_key() {
    let steps = [Step::Key("a".to_owned()), Step::Index(1)];
    assert_eq!(tree().nearest(&steps, At::Value), 7..8);
    assert_eq!(tree().nearest(&steps, At::Key), 7..8);
    assert_eq!(tree().nearest(&steps[..1], At::Key), 0..1);
    assert_eq!(tree().nearest(&[], At::Key), 0..9);
}

#[test]
fn a_missing_step_gives_the_last_one_that_exists() {
    let steps = [Step::Key("a".to_owned()), Step::Key("b".to_owned())];
    assert_eq!(tree().nearest(&steps, At::Value), 3..9);
    assert_eq!(tree().nearest(&steps, At::Key), 0..1);
}

#[test]
fn a_position_counts_characters() {
    let text = indoc! {"
        é: 1
        b"};
    assert_eq!(position(text, 6), (2, 1));
    assert_eq!(position(text, 3), (1, 3));
}

#[test]
fn a_leading_byte_order_mark_is_no_column() {
    let text = indoc! {"
        \u{feff}a: 1
        b"};
    assert_eq!(position(text, 0), (1, 1));
    assert_eq!(position(text, 3), (1, 1));
    assert_eq!(position(text, 6), (1, 4));
    assert_eq!(position(text, 8), (2, 1));
}
