//! The kind of node each shape of type needs, and the enums and wrappers
//! built from them.

use std::collections::BTreeMap;
use std::fmt;

use ctl_input::format::{Fault, Format, TOML, YAML};
use indoc::indoc;
use serde::Deserialize;
use serde::de::{Deserializer, IgnoredAny, MapAccess, Visitor};
use serde_json::{Value, json};

use crate::common::{at, refused, typed};

#[derive(Debug, Deserialize, PartialEq)]
struct Server {
    host: String,
    port: u16,
}

#[derive(Debug, Deserialize, PartialEq)]
struct Doc {
    server: Server,
}

#[derive(Debug, Deserialize, PartialEq)]
struct Labels {
    labels: Vec<String>,
}

fn expected(expected: &str, found: &str) -> Fault {
    Fault::ExpectedShape {
        expected: expected.to_owned(),
        found: found.to_owned(),
    }
}

#[test]
fn a_struct_and_a_map_need_a_mapping() {
    let text = "- 1\n";
    let refusal = refused::<Server>(&YAML, text);
    assert_eq!(refusal.fault(), &expected("a mapping", "a sequence"));
    assert!(at(text, &refusal).starts_with("- 1"));
    let text = "server: 8080\n";
    let refusal = refused::<Doc>(&YAML, text);
    assert_eq!(refusal.fault(), &expected("a mapping", "a scalar"));
    assert_eq!(at(text, &refusal), "8080");
    let text = "server = 1\n";
    let refusal = refused::<Doc>(&TOML, text);
    assert_eq!(refusal.fault(), &expected("a mapping", "a scalar"));
    assert_eq!(at(text, &refusal), "1");
    let refusal = refused::<BTreeMap<String, String>>(&YAML, "[a]\n");
    assert_eq!(refusal.fault(), &expected("a mapping", "a sequence"));
}

#[test]
fn a_sequence_a_tuple_and_a_tuple_struct_need_a_sequence() {
    #[derive(Debug, Deserialize)]
    #[expect(dead_code, reason = "only the refusal is read")]
    struct Pair(u8, u8);
    let text = "labels: {a: 1}\n";
    let refusal = refused::<Labels>(&YAML, text);
    assert_eq!(refusal.fault(), &expected("a sequence", "a mapping"));
    assert_eq!(at(text, &refusal), "{a: 1}");
    let refusal = refused::<Labels>(&YAML, "labels: x\n");
    assert_eq!(refusal.fault(), &expected("a sequence", "a scalar"));
    let refusal = refused::<Pair>(&YAML, "a: 1\n");
    assert_eq!(refusal.fault(), &expected("a sequence", "a mapping"));
}

#[test]
fn a_scalar_type_given_a_collection_reports_what_serde_expected() {
    #[derive(Debug, Deserialize)]
    struct Port {
        #[expect(dead_code, reason = "only the refusal is read")]
        port: u16,
    }
    let text = "port: [1]\n";
    let refusal = refused::<Port>(&YAML, text);
    assert_eq!(refusal.fault(), &expected("u16", "a sequence"));
    assert_eq!(at(text, &refusal), "[1]");
    let refusal = refused::<Port>(&TOML, "port = { a = 1 }\n");
    assert_eq!(refusal.fault(), &expected("u16", "a mapping"));
}

#[test]
fn a_tuple_must_match_the_length_of_its_sequence() {
    #[derive(Debug, Deserialize, PartialEq)]
    struct Pair {
        pair: (u8, u8),
    }
    assert_eq!(
        typed::<Pair>(&YAML, "pair: [1, 2]\n").unwrap(),
        Pair { pair: (1, 2) }
    );
    let text = "pair: [1]\n";
    let refusal = refused::<Pair>(&YAML, text);
    assert_eq!(
        refusal.fault(),
        &Fault::InvalidInput {
            detail: "expected a tuple of size 2, found 1 items".to_owned()
        }
    );
    assert_eq!(at(text, &refusal), "[1]");
    let refusal = refused::<Pair>(&TOML, "pair = [1, 2, 3]\n");
    assert_eq!(
        refusal.fault(),
        &Fault::InvalidInput {
            detail: "expected 2 items, found 3 items".to_owned()
        }
    );
}

#[derive(Debug, Deserialize, PartialEq)]
enum Shape {
    Empty,
    Num(u8),
    Pair(u8, u8),
    Rect { w: u8, h: u8 },
}

#[derive(Debug, Deserialize, PartialEq)]
struct Drawing {
    shape: Shape,
}

#[test]
fn an_enum_is_a_name_or_a_mapping_of_one_entry() {
    let read =
        |format: &'static dyn Format, text: &str| typed::<Drawing>(format, text).unwrap().shape;
    assert_eq!(read(&YAML, "shape: Empty\n"), Shape::Empty);
    assert_eq!(read(&YAML, "shape: {Num: 3}\n"), Shape::Num(3));
    assert_eq!(
        read(
            &YAML,
            indoc! {"
                shape:
                  Pair: [1, 2]
            "}
        ),
        Shape::Pair(1, 2)
    );
    assert_eq!(
        read(
            &YAML,
            indoc! {"
                shape:
                  Rect: {w: 1, h: 2}
            "}
        ),
        Shape::Rect { w: 1, h: 2 }
    );
    assert_eq!(read(&TOML, "shape = 'Empty'\n"), Shape::Empty);
    assert_eq!(read(&TOML, "shape = { Num = 3 }\n"), Shape::Num(3));
    assert_eq!(
        read(
            &TOML,
            indoc! {"
                [shape.Rect]
                w = 1
                h = 2
            "}
        ),
        Shape::Rect { w: 1, h: 2 }
    );
}

#[test]
fn a_variant_the_enum_lacks_is_an_unknown_variant_at_its_name() {
    let all = ["Empty", "Num", "Pair", "Rect"].to_vec();
    let text = "shape: Round\n";
    let refusal = refused::<Drawing>(&YAML, text);
    assert_eq!(
        refusal.fault(),
        &Fault::UnknownVariant {
            variant: "Round".to_owned(),
            expected: all.clone()
        }
    );
    assert_eq!(at(text, &refusal), "Round");
    let text = "shape: {Round: 1}\n";
    let refusal = refused::<Drawing>(&YAML, text);
    assert_eq!(at(text, &refusal), "Round");
    assert!(matches!(
        refusal.fault(),
        Fault::UnknownVariant {
            variant: _,
            expected: _,
        }
    ));
}

#[test]
fn any_other_node_is_not_an_enum() {
    let what = "a variant name or a mapping with one entry";
    let refusal = refused::<Drawing>(&YAML, "shape: {Num: 1, Empty: ~}\n");
    assert_eq!(refusal.fault(), &expected(what, "a mapping with 2 entries"));
    let refusal = refused::<Drawing>(&YAML, "shape: [Empty]\n");
    assert_eq!(refusal.fault(), &expected(what, "a sequence"));
    let refusal = refused::<Drawing>(&YAML, "shape: {}\n");
    assert_eq!(refusal.fault(), &expected(what, "a mapping with 0 entries"));
}

#[test]
fn a_newtype_struct_is_read_as_what_it_wraps() {
    #[derive(Debug, Deserialize, PartialEq)]
    struct Wrapped(u8);
    #[derive(Debug, Deserialize, PartialEq)]
    struct Holder {
        a: Wrapped,
    }
    assert_eq!(
        typed::<Holder>(&YAML, "a: 7\n").unwrap(),
        Holder { a: Wrapped(7) }
    );
}

#[test]
fn an_ignored_value_is_never_read() {
    let text = indoc! {"
        host: h
        port: 1
        extra: .inf
        more: !!int nope
    "};
    let value = typed::<Server>(&YAML, text).unwrap();
    assert_eq!(value.port, 1);
}

#[test]
fn a_flattened_map_and_an_untagged_enum_read_through_a_typeless_buffer() {
    #[derive(Debug, Deserialize, PartialEq)]
    // ast-grep-ignore: serde-buffered-input -- tests serde(flatten) structs
    struct Assets {
        name: String,
        #[serde(flatten)]
        targets: BTreeMap<String, Vec<String>>,
    }
    #[derive(Debug, Deserialize, PartialEq)]
    #[serde(untagged)]
    // ast-grep-ignore: serde-buffered-input -- tests serde(untagged) enums
    enum Setting {
        List(Vec<String>),
        Word(String),
    }
    let assets_yaml = indoc! {"
        name: n
        linux: [a]
        mac: [b, c]
    "};
    let assets = typed::<Assets>(&YAML, assets_yaml).unwrap();
    assert_eq!(assets.targets.len(), 2);
    let settings_yaml = indoc! {"
        a: [x]
        b: y
    "};
    let settings = typed::<BTreeMap<String, Setting>>(&YAML, settings_yaml).unwrap();
    assert_eq!(settings["a"], Setting::List(vec!["x".to_owned()]));
    assert_eq!(settings["b"], Setting::Word("y".to_owned()));
    let refusal = refused::<BTreeMap<String, Setting>>(&YAML, "up: .inf\n");
    assert!(matches!(
        refusal.fault(),
        Fault::InvalidInput { detail } if detail.contains("non-finite")
    ));
}

#[test]
fn a_typeless_read_of_a_mapping_keeps_the_nesting() {
    let text = indoc! {"
        z: 1
        a: {c: [1, {d: 2}]}
    "};
    let value = typed::<Value>(&YAML, text).unwrap();
    assert_eq!(value, json!({"z": 1, "a": {"c": [1, {"d": 2}]}}));
}

/// The keys of a mapping, in the order the Deserializer visits them.
#[derive(Debug, PartialEq)]
struct Visited(Vec<String>);

impl<'de> Deserialize<'de> for Visited {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Keys;

        impl<'de> Visitor<'de> for Keys {
            type Value = Visited;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a mapping")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Visited, A::Error> {
                let mut keys = Vec::new();
                while let Some(key) = map.next_key::<String>()? {
                    map.next_value::<IgnoredAny>()?;
                    keys.push(key);
                }
                Ok(Visited(keys))
            }
        }
        deserializer.deserialize_map(Keys)
    }
}

#[test]
fn entries_are_visited_in_the_order_they_are_written() {
    let written = |keys: &[&str]| Visited(keys.iter().map(|key| (*key).to_owned()).collect());
    let yaml = indoc! {"
        z: 1
        a: {c: 1}
        m: [1]
    "};
    assert_eq!(
        typed::<Visited>(&YAML, yaml).unwrap(),
        written(&["z", "a", "m"])
    );
    let toml = indoc! {"
        z = 1
        a = 2
        [m]
        b = 3
    "};
    assert_eq!(
        typed::<Visited>(&TOML, toml).unwrap(),
        written(&["z", "a", "m"])
    );
}
