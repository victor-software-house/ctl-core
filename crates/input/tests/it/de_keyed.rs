//! `Keyed` reads and writes externally tagged enums from one mapping without
//! serde's content buffer.

use std::collections::BTreeMap;

use ctl_input::de::{Keyed, Tagged, VariantKey};
use ctl_input::format::{Fault, JSON, TOML, YAML};
use indoc::indoc;
use serde::{Deserialize, Serialize};

use crate::common::{at, refused, typed};

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Source {
    Git { url: String, depth: u8 },
    Path { dir: String },
    Empty,
}

impl VariantKey for Source {
    const KEY: &'static str = "type";
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
struct Doc {
    source: Keyed<Source>,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
struct GitSpec {
    url: String,
    depth: u8,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
struct TransparentGit(GitSpec);

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum WrappedSource {
    Git(TransparentGit),
    Map(BTreeMap<String, u8>),
    Empty,
}

impl VariantKey for WrappedSource {
    const KEY: &'static str = "type";
}

#[test]
fn struct_variant_reads_yaml_with_yaml_scalar_rules() {
    let doc = typed::<Doc>(&YAML, "source: {type: git, url: x, depth: '3'}").unwrap();
    assert_eq!(
        doc,
        Doc {
            source: Keyed(Source::Git {
                url: "x".to_owned(),
                depth: 3,
            }),
        }
    );
}

#[test]
fn struct_variant_reads_toml_and_json() {
    let toml_text = indoc! {r#"
        [source]
        type = "git"
        url = "x"
        depth = 3
    "#};
    let json_text = r#"{"source": {"type": "git", "url": "x", "depth": 3}}"#;
    let expected = Doc {
        source: Keyed(Source::Git {
            url: "x".to_owned(),
            depth: 3,
        }),
    };
    assert_eq!(typed::<Doc>(&TOML, toml_text).unwrap(), expected);
    assert_eq!(typed::<Doc>(&JSON, json_text).unwrap(), expected);
}

#[test]
fn unit_variant_accepts_key_alone_and_rejects_extra_entries() {
    let expected = Doc {
        source: Keyed(Source::Empty),
    };
    assert_eq!(
        typed::<Doc>(&YAML, "source: {type: empty}").unwrap(),
        expected
    );
    assert_eq!(
        typed::<Doc>(
            &TOML,
            indoc! {r#"
            [source]
            type = "empty"
        "#}
        )
        .unwrap(),
        expected
    );
    assert_eq!(
        typed::<Doc>(&JSON, r#"{"source": {"type": "empty"}}"#).unwrap(),
        expected
    );

    let extra_text = "source: {type: empty, url: x}";
    let refusal = refused::<Doc>(&YAML, extra_text);
    assert_eq!(
        refusal.fault(),
        &Fault::ExpectedShape {
            expected: "no entries besides the variant key".to_owned(),
            found: "an extra entry".to_owned(),
        }
    );
    assert_eq!(at(extra_text, &refusal), "url");
}

#[test]
fn newtype_struct_and_map_variants_read_remaining_entries() {
    #[derive(Debug, Deserialize, PartialEq, Eq)]
    struct WrappedDoc {
        source: Keyed<WrappedSource>,
    }
    let expected = WrappedDoc {
        source: Keyed(WrappedSource::Git(TransparentGit(GitSpec {
            url: "x".to_owned(),
            depth: 3,
        }))),
    };
    assert_eq!(
        typed::<WrappedDoc>(&YAML, "source: {type: git, url: x, depth: '3'}").unwrap(),
        expected
    );
    assert_eq!(
        typed::<WrappedDoc>(
            &JSON,
            r#"{"source": {"type": "git", "url": "x", "depth": 3}}"#
        )
        .unwrap(),
        expected
    );

    let map_doc = typed::<WrappedDoc>(&YAML, "source: {type: map, a: '1', b: 2}").unwrap();
    assert_eq!(
        map_doc,
        WrappedDoc {
            source: Keyed(WrappedSource::Map(BTreeMap::from([
                ("a".to_owned(), 1),
                ("b".to_owned(), 2),
            ]))),
        }
    );
}

#[test]
fn unknown_variant_sits_on_the_key_value_and_names_variants() {
    let yaml_text = "source: {type: svn, url: x}";
    let refusal = refused::<Doc>(&YAML, yaml_text);
    assert_eq!(
        refusal.fault(),
        &Fault::UnknownVariant {
            variant: "svn".to_owned(),
            expected: vec!["git", "path", "empty"],
        }
    );
    assert_eq!(at(yaml_text, &refusal), "svn");

    let toml_text = indoc! {r#"
        [source]
        type = "svn"
        url = "x"
    "#};
    let toml_refusal = refused::<Doc>(&TOML, toml_text);
    assert_eq!(at(toml_text, &toml_refusal), r#""svn""#);

    let json_text = r#"{"source": {"type": "svn", "url": "x"}}"#;
    let json_refusal = refused::<Doc>(&JSON, json_text);
    assert_eq!(at(json_text, &json_refusal), r#""svn""#);
}

#[test]
fn bad_field_sits_on_that_field_value() {
    let yaml_text = "source: {type: git, url: x, depth: lots}";
    let refusal = refused::<Doc>(&YAML, yaml_text);
    assert_eq!(at(yaml_text, &refusal), "lots");

    let toml_text = indoc! {r#"
        [source]
        type = "git"
        url = "x"
        depth = "lots"
    "#};
    let toml_refusal = refused::<Doc>(&TOML, toml_text);
    assert_eq!(at(toml_text, &toml_refusal), r#""lots""#);

    let json_text = r#"{"source": {"type": "git", "url": "x", "depth": "lots"}}"#;
    let json_refusal = refused::<Doc>(&JSON, json_text);
    assert_eq!(at(json_text, &json_refusal), r#""lots""#);
}

#[test]
fn missing_key_and_missing_field_sit_on_the_mapping() {
    let missing_key_yaml = indoc! {"
        source:
          url: x
    "};
    let refusal = refused::<Doc>(&YAML, missing_key_yaml);
    assert_eq!(refusal.fault(), &Fault::MissingField { field: "type" });
    assert_eq!(at(missing_key_yaml, &refusal), "source");

    let missing_key_root = "url: x";
    let root_refusal = refused::<Keyed<Source>>(&YAML, missing_key_root);
    assert_eq!(root_refusal.fault(), &Fault::MissingField { field: "type" });
    assert_eq!(root_refusal.span(), Some(0..0));

    let missing_field_yaml = indoc! {"
        source:
          type: git
          url: x
    "};
    let field_refusal = refused::<Doc>(&YAML, missing_field_yaml);
    assert_eq!(
        field_refusal.fault(),
        &Fault::MissingField { field: "depth" }
    );
    assert_eq!(at(missing_field_yaml, &field_refusal), "source");

    let missing_key_toml = indoc! {r#"
        [source]
        url = "x"
    "#};
    let toml_refusal = refused::<Doc>(&TOML, missing_key_toml);
    assert_eq!(toml_refusal.fault(), &Fault::MissingField { field: "type" });
    assert_eq!(at(missing_key_toml, &toml_refusal), "source");

    let missing_key_json = r#"{"source": {"url": "x"}}"#;
    let json_refusal = refused::<Doc>(&JSON, missing_key_json);
    assert_eq!(json_refusal.fault(), &Fault::MissingField { field: "type" });
    assert_eq!(at(missing_key_json, &json_refusal), r#""source""#);
}

#[test]
fn unknown_fields_follow_deny_unknown_fields_and_sit_on_their_key() {
    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "lowercase", deny_unknown_fields)]
    enum StrictSource {
        Git {
            #[expect(dead_code, reason = "only the refusal is read")]
            url: String,
        },
    }

    impl VariantKey for StrictSource {
        const KEY: &'static str = "type";
    }

    #[derive(Debug, Deserialize)]
    struct StrictDoc {
        #[expect(dead_code, reason = "only the refusal is read")]
        source: Keyed<StrictSource>,
    }

    let text = "source: {type: git, url: x, extra: 1}";
    let refusal = refused::<StrictDoc>(&YAML, text);
    assert_eq!(
        refusal.fault(),
        &Fault::UnknownField {
            field: "extra".to_owned(),
            expected: vec!["url"],
        }
    );
    assert_eq!(at(text, &refusal), "extra");
}

#[test]
fn unsupported_shapes_refuse_on_the_mapping() {
    #[derive(Debug, Deserialize, Serialize)]
    #[serde(rename_all = "lowercase")]
    enum BadShapes {
        Count(u8),
        Pair(u8, u8),
    }

    impl VariantKey for BadShapes {
        const KEY: &'static str = "type";
    }

    #[derive(Debug, Deserialize)]
    struct BadDoc {
        #[expect(dead_code, reason = "only the refusal is read")]
        source: Keyed<BadShapes>,
    }

    #[derive(Debug, Deserialize, Serialize)]
    struct NotAnEnum {
        x: u8,
    }
    impl VariantKey for NotAnEnum {
        const KEY: &'static str = "type";
    }

    let scalar_newtype_text = "source: {type: count}";
    let refusal = refused::<BadDoc>(&YAML, scalar_newtype_text);
    assert_eq!(at(scalar_newtype_text, &refusal), "{type: count}");

    let tuple_variant_text = "source: {type: pair}";
    let tuple_refusal = refused::<BadDoc>(&YAML, tuple_variant_text);
    assert_eq!(
        tuple_refusal.fault(),
        &Fault::ExpectedShape {
            expected: "a struct, newtype, or unit variant".to_owned(),
            found: "a tuple variant".to_owned(),
        }
    );
    assert_eq!(at(tuple_variant_text, &tuple_refusal), "{type: pair}");

    let scalar_node = "source: git";
    let kind_refusal = refused::<Doc>(&YAML, scalar_node);
    assert_eq!(
        kind_refusal.fault(),
        &Fault::ExpectedShape {
            expected: "a mapping".to_owned(),
            found: "a scalar".to_owned(),
        }
    );
    assert_eq!(at(scalar_node, &kind_refusal), "git");

    let non_enum = refused::<Keyed<NotAnEnum>>(&YAML, "type: a\n");
    assert_eq!(
        non_enum.fault(),
        &Fault::InvalidInput {
            detail: "Keyed<T> requires an externally tagged enum".to_owned(),
        }
    );
    assert_eq!(
        serde_json::to_string(&Keyed(NotAnEnum { x: 1 }))
            .unwrap_err()
            .to_string(),
        "Keyed<T> can only serialize an externally tagged enum with unit, struct, or newtype-struct variants"
    );
    assert_eq!(
        serde_json::to_string(&Keyed(BadShapes::Count(1)))
            .unwrap_err()
            .to_string(),
        "Keyed<T> newtype variant payload must serialize as a struct or map"
    );
    assert_eq!(
        serde_json::to_string(&Keyed(BadShapes::Pair(1, 2)))
            .unwrap_err()
            .to_string(),
        "Keyed<T> can only serialize an externally tagged enum with unit, struct, or newtype-struct variants"
    );
}

#[test]
fn keyed_composes_with_tagged_without_buffering() {
    #[derive(Debug, Deserialize, PartialEq, Eq)]
    #[serde(rename_all = "lowercase")]
    enum TaggedSource {
        Git { url: String, depth: Tagged<u8> },
    }

    impl VariantKey for TaggedSource {
        const KEY: &'static str = "type";
    }

    #[derive(Debug, Deserialize, PartialEq, Eq)]
    struct TaggedDoc {
        source: Tagged<Keyed<TaggedSource>>,
    }

    let doc = typed::<TaggedDoc>(
        &YAML,
        "source: !custom {type: git, url: x, depth: !override 3}",
    )
    .unwrap();
    assert_eq!(
        doc,
        TaggedDoc {
            source: Tagged(
                Keyed(TaggedSource::Git {
                    url: "x".to_owned(),
                    depth: Tagged(3, Some("!override".to_owned())),
                }),
                Some("!custom".to_owned()),
            ),
        }
    );
}

#[test]
fn another_deserializer_fails_naming_ctl_input() {
    let mapping_err =
        serde_json::from_str::<Keyed<Source>>(r#"{"type":"git","url":"x","depth":3}"#)
            .unwrap_err()
            .to_string();
    assert_eq!(
        mapping_err.split(" at line ").next(),
        Some("Keyed<T> can only be deserialized through ctl-input")
    );

    let seq_err = serde_json::from_str::<Keyed<Source>>("[]")
        .unwrap_err()
        .to_string();
    assert_eq!(
        seq_err.split(" at line ").next(),
        Some("Keyed<T> can only be deserialized through ctl-input")
    );

    let scalar_err = serde_json::from_str::<Keyed<Source>>("42")
        .unwrap_err()
        .to_string();
    assert_eq!(
        scalar_err.split(" at line ").next(),
        Some("invalid type: integer `42`, expected a keyed enum read through ctl-input")
    );
}

#[test]
fn serialization_writes_key_first_and_round_trips() {
    let git = Keyed(Source::Git {
        url: "x".to_owned(),
        depth: 3,
    });
    let git_json = serde_json::to_string(&git).unwrap();
    assert_eq!(git_json, r#"{"type":"git","url":"x","depth":3}"#);
    assert_eq!(typed::<Keyed<Source>>(&JSON, &git_json).unwrap(), git);

    let empty = Keyed(Source::Empty);
    let empty_json = serde_json::to_string(&empty).unwrap();
    assert_eq!(empty_json, r#"{"type":"empty"}"#);
    assert_eq!(typed::<Keyed<Source>>(&JSON, &empty_json).unwrap(), empty);

    let wrapped = Keyed(WrappedSource::Git(TransparentGit(GitSpec {
        url: "x".to_owned(),
        depth: 3,
    })));
    let wrapped_json = serde_json::to_string(&wrapped).unwrap();
    assert_eq!(wrapped_json, r#"{"type":"git","url":"x","depth":3}"#);
    assert_eq!(
        typed::<Keyed<WrappedSource>>(&JSON, &wrapped_json).unwrap(),
        wrapped
    );

    let mapped = Keyed(WrappedSource::Map(BTreeMap::from([
        ("a".to_owned(), 1),
        ("b".to_owned(), 2),
    ])));
    let mapped_json = serde_json::to_string(&mapped).unwrap();
    assert_eq!(mapped_json, r#"{"type":"map","a":1,"b":2}"#);
    assert_eq!(
        typed::<Keyed<WrappedSource>>(&JSON, &mapped_json).unwrap(),
        mapped
    );
}
