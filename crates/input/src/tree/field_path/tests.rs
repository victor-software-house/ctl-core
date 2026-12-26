#[cfg(feature = "validate")]
use garde::error::{NoKey, Path};

use super::*;

#[test]
fn a_path_prints_as_garde_prints_a_field() {
    let path = FieldPath::root()
        .key("files")
        .key("docs/**/*.md")
        .key("vocab")
        .index(1);
    assert_eq!(path.to_string(), "files.docs/**/*.md.vocab[1]");
    assert_eq!(FieldPath::root().index(0).key("a").to_string(), "[0].a");
    assert_eq!(FieldPath::root().to_string(), "");
}

#[cfg(feature = "validate")]
#[test]
fn a_garde_path_converts_from_its_parts() {
    let path = Path::new("files")
        .join("docs/**/*.md")
        .join("vocab")
        .join(0_usize);
    assert_eq!(
        FieldPath::from(&path).steps(),
        [
            Step::Key("files".to_owned()),
            Step::Key("docs/**/*.md".to_owned()),
            Step::Key("vocab".to_owned()),
            Step::Index(0),
        ]
    );
    assert_eq!(path.to_string(), "files.docs/**/*.md.vocab[0]");
}

#[cfg(feature = "validate")]
#[test]
fn a_numeric_key_stays_a_key_and_a_keyless_part_is_dropped() {
    let path = Path::new("files")
        .join("2")
        .join(NoKey::default())
        .join("label");
    assert_eq!(
        FieldPath::from(&path).steps(),
        [
            Step::Key("files".to_owned()),
            Step::Key("2".to_owned()),
            Step::Key("label".to_owned()),
        ]
    );
}
