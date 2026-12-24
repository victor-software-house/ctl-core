use std::io::Error as IoError;
use std::iter;

use anyhow::anyhow;
use serde::ser::SerializeMap as _;
use serde::{Serialize, Serializer};

use super::{Records, drain, settle};
use crate::document::Document;
use crate::view::Present;

/// An enum with no `tag = "type"`: it serializes as `{"Tick": {...}}`.
#[derive(Serialize)]
enum Untagged {
    Tick { n: usize },
}

impl Present for Untagged {
    fn present(&self) -> Document {
        Document::new()
    }
}

#[test]
#[should_panic(expected = "string `type` field")]
fn a_record_without_a_type_field_panics_in_a_debug_build() {
    let _ = Records::new(Untagged::Tick { n: 1 }, iter::empty());
}

/// A record that has a `type` field only when `typed` is set.
struct Maybe {
    typed: bool,
}

impl Serialize for Maybe {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(1))?;
        if self.typed {
            map.serialize_entry("type", "tick")?;
        } else {
            map.serialize_entry("n", &1)?;
        }
        map.end()
    }
}

impl Present for Maybe {
    fn present(&self) -> Document {
        Document::new()
    }
}

#[test]
#[should_panic(expected = "string `type` field")]
fn a_record_after_the_header_without_a_type_field_panics_in_a_debug_build() {
    let records = Records::new(
        Maybe { typed: true },
        iter::once(Ok(Maybe { typed: false })),
    );
    let _ = drain(records);
}

#[test]
fn a_write_error_never_hides_the_failure_of_the_iterator() {
    let settled = settle(
        Some(anyhow!("the third record failed")),
        Err(IoError::other("the disk is full")),
    );
    let failure = settled.ok().flatten().map(|error| error.to_string());
    assert_eq!(failure.as_deref(), Some("the third record failed"));
}
