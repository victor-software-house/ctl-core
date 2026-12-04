//! Uniform `.config/<stem>.<ext>` discovery across TOML, YAML, JSON, and JSONC.
#![allow(
    missing_docs,
    reason = "an integration test crate has no public API to document"
)]
#![cfg(all(feature = "input", feature = "fixture"))]

use std::io::ErrorKind;

use ctl_core::fixture::Suite;
use ctl_core::indoc;
use ctl_core::input::{CONFIG_DIR, Formats, Input};
use serde::Deserialize;

#[derive(Debug, Deserialize, PartialEq, Eq)]
struct Settings {
    name: String,
}

#[test]
fn open_config_discovers_every_supported_format() {
    let suite = Suite::new("input-config");
    let cases = [
        (
            "toml",
            ".config/ver.toml",
            indoc! {"
                name = 'toml-config'
            "},
            "toml-config",
        ),
        (
            "yaml",
            ".config/ver.yaml",
            indoc! {"
                name: yaml-config
            "},
            "yaml-config",
        ),
        (
            "yml",
            ".config/ver.yml",
            indoc! {"
                name: yml-config
            "},
            "yml-config",
        ),
        (
            "json",
            ".config/ver.json",
            indoc! {r#"
                {"name": "json-config"}
            "#},
            "json-config",
        ),
        (
            "jsonc",
            ".config/ver.jsonc",
            indoc! {r#"
                {
                  // comment
                  "name": "jsonc-config",
                }
            "#},
            "jsonc-config",
        ),
    ];

    assert_eq!(CONFIG_DIR, ".config");
    for (label, relative, body, expected) in cases {
        let root = suite.scenario(label);
        let written = root.file(relative, body);
        let discovered = Input::discover_config(root.path(), "ver").unwrap();
        assert_eq!(discovered.as_deref(), Some(written.as_path()));
        let loaded: Settings = Input::open_config(root.path(), "ver")
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(
            loaded,
            Settings {
                name: expected.to_owned()
            }
        );
    }
}

#[test]
fn open_config_returns_not_found_naming_default_toml_path() {
    let suite = Suite::new("input-config-missing");
    let root = suite.scenario("empty");
    assert_eq!(Input::discover_config(root.path(), "ver").unwrap(), None);
    let error = Input::open_config(root.path(), "ver").unwrap_err();
    assert_eq!(error.io_failure(), Some(ErrorKind::NotFound));
    assert!(
        error.name.ends_with(".config/ver.toml"),
        "expected default TOML path in name: {}",
        error.name
    );
    assert_eq!(
        error.problems[0].message,
        "config file not found; name the file *.json, *.jsonc, *.toml, *.yaml, or *.yml"
    );
}

#[test]
fn discover_refuses_multiple_config_files_for_the_same_stem() {
    let suite = Suite::new("input-config-conflict");
    let root = suite.scenario("two");
    let toml = root.file(
        ".config/ver.toml",
        indoc! {"
            name = 'a'
        "},
    );
    let yaml = root.file(
        ".config/ver.yaml",
        indoc! {"
            name: b
        "},
    );
    let error = Formats::builtin()
        .open_config(root.path(), "ver")
        .unwrap_err();
    assert_eq!(error.io_failure(), None);
    let shown = error.to_string();
    assert!(shown.contains("multiple config files found"), "{shown}");
    assert!(shown.contains(&toml.display().to_string()), "{shown}");
    assert!(shown.contains(&yaml.display().to_string()), "{shown}");
}
