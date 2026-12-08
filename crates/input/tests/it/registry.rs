//! The registry: its order, its builders, how it finds a format for a file,
//! and a format written outside the crate.

use std::borrow::Cow;
use std::path::Path;

use ctl_input::format::{
    Fault, Format, JSON, JSONC, Mismatch, Reading, Refusal, Resolved, TOML, Wanted, YAML,
};
use ctl_input::tree::{Node, NodeKind, Scalar, ScalarStyle, Tag};
use ctl_input::{Formats, Limits};
use rstest::rstest;

use crate::common::{entries, get, read, source, value};

/// `key=value` lines into a flat mapping: one span per key and per value.
struct Kv;

static KV: Kv = Kv;

impl Format for Kv {
    fn name(&self) -> &'static str {
        "kv"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["kv"]
    }

    fn read(&self, text: &str, _limits: &Limits, _reading: Reading) -> Result<Node, Refusal> {
        let mut pairs = Vec::new();
        let mut offset = 0;
        for line in text.split_inclusive('\n') {
            let content = line.trim_end_matches('\n');
            let Some((key, value)) = content.split_once('=') else {
                let span = offset..offset + content.len();
                let detail = "expected key=value".to_owned();
                return Err(Refusal::new(Fault::Syntax { detail }, Some(span), None));
            };
            let key_span = offset..offset + key.len();
            let value_start = offset + key.len() + 1;
            let value_span = value_start..value_start + value.len();
            pairs.push((
                Node::scalar(key_span, Scalar::new(key, ScalarStyle::Plain)),
                Node::scalar(value_span, Scalar::new(value, ScalarStyle::Plain)),
            ));
            offset += line.len();
        }
        Ok(Node::mapping(0..text.len(), pairs))
    }

    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "Wanted is non_exhaustive, so a match outside the crate needs a wildcard"
    )]
    fn resolve<'a>(
        &self,
        scalar: &'a Scalar,
        _tag: Option<&Tag>,
        wanted: Wanted,
    ) -> Result<Resolved<'a>, Mismatch> {
        let text = scalar.value();
        match wanted {
            Wanted::Any | Wanted::Str => Ok(Resolved::Str(Cow::Borrowed(text))),
            Wanted::Int => text
                .parse()
                .map(Resolved::Int)
                .map_err(|_error| Mismatch::new(wanted)),
            _ => Err(Mismatch::new(wanted)),
        }
    }
}

/// A format that takes the name `yaml` and the extension `alt`.
struct Alternate;

static ALTERNATE: Alternate = Alternate;

impl Format for Alternate {
    fn name(&self) -> &'static str {
        "yaml"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["alt"]
    }

    fn read(&self, text: &str, limits: &Limits, reading: Reading) -> Result<Node, Refusal> {
        YAML.read(text, limits, reading)
    }

    fn resolve<'a>(
        &self,
        scalar: &'a Scalar,
        tag: Option<&Tag>,
        wanted: Wanted,
    ) -> Result<Resolved<'a>, Mismatch> {
        YAML.resolve(scalar, tag, wanted)
    }
}

fn names(formats: &Formats) -> Vec<&'static str> {
    formats.names().collect()
}

/// The message of the one problem `formats` finds with the file `path`.
fn refusal(formats: &Formats, path: &str) -> String {
    let Err(error) = formats.of(Path::new(path)) else {
        panic!("{path} was accepted");
    };
    assert_eq!(
        error.problems.len(),
        1,
        "expected one problem for {path}: {error}"
    );
    assert_eq!(
        error.problems[0].line, None,
        "expected no line for {path}: {error}"
    );
    error.problems[0].message.clone()
}

fn accepted(formats: &Formats, path: &str) -> &'static str {
    formats
        .of(Path::new(path))
        .unwrap_or_else(|error| panic!("{error}"))
        .name()
}

#[test]
fn the_builtin_registry_holds_toml_then_yaml_then_jsonc_then_json() {
    assert_eq!(
        names(&Formats::builtin()),
        ["toml", "yaml", "jsonc", "json"]
    );
    let formats = Formats::builtin();
    assert_eq!(formats.get("yaml").map(Format::name), Some("yaml"));
    assert_eq!(
        formats.get("toml").map(Format::extensions),
        Some(&["toml"][..])
    );
    assert_eq!(
        formats.get("jsonc").map(Format::extensions),
        Some(&["jsonc"][..])
    );
    assert_eq!(
        formats.get("json").map(Format::extensions),
        Some(&["json"][..])
    );
    assert!(formats.get("ini").is_none());
}

#[test]
fn a_format_is_a_trait_object_a_registry_can_hold() {
    let held: Vec<&'static dyn Format> = vec![&TOML, &YAML, &JSONC, &JSON, &KV];
    let names: Vec<_> = held.iter().map(|format| format.name()).collect();
    assert_eq!(names, ["toml", "yaml", "jsonc", "json", "kv"]);
}

#[test]
fn adding_a_name_that_is_registered_replaces_it_in_place() {
    let formats = Formats::builtin().add(&ALTERNATE);
    assert_eq!(names(&formats), ["toml", "yaml", "jsonc", "json"]);
    assert_eq!(accepted(&formats, "app.alt"), "yaml");
    assert_eq!(
        refusal(&formats, "app.yaml"),
        "unsupported extension .yaml; name the file *.alt, *.json, *.jsonc, or *.toml"
    );
}

#[test]
fn adding_a_new_name_appends_it() {
    let formats = Formats::builtin().add(&KV);
    assert_eq!(names(&formats), ["toml", "yaml", "jsonc", "json", "kv"]);
}

#[test]
fn removing_a_format_leaves_the_others_in_order() {
    let formats = Formats::builtin().add(&KV).remove("yaml");
    assert_eq!(names(&formats), ["toml", "jsonc", "json", "kv"]);
    assert!(formats.get("yaml").is_none());
    assert_eq!(
        names(&formats.remove("absent")),
        ["toml", "jsonc", "json", "kv"]
    );
}

#[test]
fn an_extension_finds_its_format_without_regard_to_case() {
    let formats = Formats::builtin();
    assert_eq!(accepted(&formats, "app.yaml"), "yaml");
    assert_eq!(accepted(&formats, "app.yml"), "yaml");
    assert_eq!(accepted(&formats, "dir/APP.YAML"), "yaml");
    assert_eq!(accepted(&formats, "app.json"), "json");
    assert_eq!(accepted(&formats, "APP.Json"), "json");
    assert_eq!(accepted(&formats, "app.jsonc"), "jsonc");
    assert_eq!(accepted(&formats, "APP.JSONC"), "jsonc");
    assert_eq!(accepted(&formats, "app.toml"), "toml");
    assert_eq!(accepted(&formats, "app.TOML"), "toml");
}

#[test]
fn a_refusal_lists_every_registered_extension_sorted() {
    let both = Formats::builtin();
    assert_eq!(
        refusal(&both, "app.ini"),
        "unsupported extension .ini; name the file *.json, *.jsonc, *.toml, *.yaml, or *.yml"
    );
    assert_eq!(
        refusal(&both, "app"),
        "no file extension; name the file *.json, *.jsonc, *.toml, *.yaml, or *.yml"
    );
    assert_eq!(
        refusal(&both.clone().remove("toml"), "app.toml"),
        "unsupported extension .toml; name the file *.json, *.jsonc, *.yaml, or *.yml"
    );
    assert_eq!(
        refusal(&both.clone().remove("yaml"), "app.yaml"),
        "unsupported extension .yaml; name the file *.json, *.jsonc, or *.toml"
    );
    assert_eq!(
        refusal(&both.add(&KV), "app.ini"),
        "unsupported extension .ini; name the file *.json, *.jsonc, *.kv, *.toml, *.yaml, or *.yml"
    );
}

#[rstest]
#[case::yaml("app.yaml", "unsupported extension .yaml; no format is registered")]
#[case::yml("app.yml", "unsupported extension .yml; no format is registered")]
#[case::json("app.json", "unsupported extension .json; no format is registered")]
#[case::jsonc("app.jsonc", "unsupported extension .jsonc; no format is registered")]
#[case::toml("app.toml", "unsupported extension .toml; no format is registered")]
#[case::kv("app.kv", "unsupported extension .kv; no format is registered")]
#[case::no_extension("app", "no file extension; no format is registered")]
fn an_empty_registry_refuses_every_extension(#[case] path: &str, #[case] expected: &str) {
    let empty = Formats::empty();
    assert_eq!(names(&empty), Vec::<&str>::new());
    assert_eq!(refusal(&empty, path), expected);
}

#[test]
fn the_error_names_the_file() {
    let error = Formats::builtin()
        .of(Path::new("dir/app.ini"))
        .err()
        .unwrap();
    assert_eq!(error.name, "dir/app.ini");
}

#[test]
fn a_format_written_outside_the_crate_is_found_read_and_resolved() {
    let formats = Formats::builtin().add(&KV);
    let format = formats.of(Path::new("app.kv")).unwrap();
    assert_eq!(format.name(), "kv");
    // ast-grep-ignore: no-escaped-newline -- TODO(CTC-075)
    let text = "name=release\nport=x\nretries=3\n";
    let root = read(format, text);
    let keys: Vec<_> = entries(&root)
        .iter()
        .map(|(key, _)| source(text, key))
        .collect();
    assert_eq!(keys, ["name", "port", "retries"]);
    let port = get(&root, "port");
    assert_eq!(source(text, port), "x");
    assert_eq!(
        text[..port.span().start].matches('\n').count(),
        1,
        "line 2 of 3"
    );
    assert_eq!(
        format.resolve(scalar_of(port), None, Wanted::Int),
        Err(Mismatch::new(Wanted::Int))
    );
    let retries = scalar_of(get(&root, "retries"));
    assert_eq!(
        format.resolve(retries, None, Wanted::Int),
        Ok(Resolved::Int(3))
    );
    assert_eq!(value(get(&root, "name")), "release");
}

fn scalar_of(node: &Node) -> &Scalar {
    let NodeKind::Scalar(scalar) = node.kind() else {
        panic!("not a scalar");
    };
    scalar
}

#[test]
fn a_format_outside_the_crate_refuses_with_a_span() {
    let refusal = KV
        // ast-grep-ignore: no-escaped-newline -- TODO(CTC-075)
        .read("a=1\nbroken\n", &Limits::NONE, Reading::Strict)
        .unwrap_err();
    assert_eq!(refusal.span(), Some(4..10));
    assert_eq!(refusal.defined_at(), None);
    assert!(matches!(refusal.fault(), Fault::Syntax { detail: _ }));
}
