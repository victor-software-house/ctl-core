//! Uniform `.config/<stem>.<ext>` discovery across TOML, YAML, JSONC, and JSON.
use std::io::ErrorKind;

use ctl_core::fixture::Suite;
use ctl_core::indoc;
use ctl_core::input::{CONFIG_DIR, Formats, Input, Limits, Loosened, use_repo_limits};
use serde::Deserialize;
use serde::de::IgnoredAny;

use crate::common::child;

const CHILD: child::Scope = child::Scope::new("CTL_CORE_INPUT_CONFIG_CHILD", "input_config");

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
    assert_eq!(
        error.problems[0].message,
        format!(
            "multiple config files found: {}, {}; keep only one",
            toml.display(),
            yaml.display()
        )
    );
}

#[test]
fn repo_limits_in_jsonc_reports_the_discovered_file_in_warnings_and_errors() {
    if child::in_child(
        CHILD,
        "repo_limits_in_jsonc_reports_the_discovered_file_in_warnings_and_errors",
        &[],
    )
    .is_some()
    {
        return;
    }
    let suite = Suite::new("input-config-limits-jsonc");
    let root = suite.scenario("replay-jsonc");
    root.file(
        ".config/input.jsonc",
        indoc! {r#"
            {
              // JSONC repository limits file
              "limits": {
                "max_total_replayed_events": 2000000,
              },
            }
        "#},
    );
    let loosened = use_repo_limits(root.path()).unwrap();
    assert_eq!(
        loosened,
        [Loosened {
            file: ".config/input.jsonc".to_owned(),
            field: "max_total_replayed_events",
            value: "2000000".to_owned(),
            default: "1000000".to_owned(),
        }],
        "a raised replay limit is reported with the discovered file path"
    );
    assert_eq!(
        loosened[0].to_string(),
        ".config/input.jsonc raises max_total_replayed_events to 2000000, above the default 1000000"
    );
    let error = Input::new(
        "deep.yaml",
        indoc! {"
            a:
              b:
                c:
                  d:
                    e: 1
        "},
    )
    .limits(Limits {
        max_depth: Some(2),
        ..Limits::NONE
    })
    .parse::<IgnoredAny>()
    .unwrap_err();
    assert!(
        error
            .to_string()
            .ends_with("exceeds max_depth (2); raise limits.max_depth in .config/input.jsonc"),
        "a limit error names the loaded .config/input.jsonc instead of .config/input.toml: {error}"
    );
}
