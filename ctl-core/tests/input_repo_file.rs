//! Repository limits file diagnostics and built-in registry isolation.
//!
//! Runs in its own integration test binary because installing a `.yaml`
//! repository limits file and overriding `default_formats` mutate
//! process-global state.
#![allow(
    missing_docs,
    reason = "an integration test crate has no public API to document"
)]
#![cfg(all(feature = "input", feature = "input-toml", feature = "fixture"))]

use ctl_core::fixture::Suite;
use ctl_core::indoc;
use ctl_core::input::{
    Formats, Input, Limits, REPO_FILE, YAML, set_default_formats, set_default_limits,
    use_repo_limits,
};
use serde::de::IgnoredAny;

fn depth(limit: usize) -> Limits {
    Limits {
        max_depth: Some(limit),
        ..Limits::NONE
    }
}

#[test]
fn non_default_repo_limits_file_names_itself_and_ignores_default_formats() {
    let suite = Suite::new("input-repo-file");
    let deep = Input::new("deep.yaml", "a: { b: { c: { d: { e: 1 } } } }");

    let yaml_repo = suite.scenario("yaml-repo");
    yaml_repo.file(".config/input.yaml", "limits: { max_depth: 128 }");
    let yaml_loosened = use_repo_limits(yaml_repo.path()).unwrap();
    assert_eq!(yaml_loosened.len(), 1);
    assert_eq!(yaml_loosened[0].file, ".config/input.yaml");
    assert_eq!(
        yaml_loosened[0].to_string(),
        ".config/input.yaml raises max_depth to 128, above the default 64"
    );
    let error = deep
        .clone()
        .limits(depth(4))
        .parse::<IgnoredAny>()
        .unwrap_err();
    assert_eq!(
        error.problems[0].message,
        "exceeds max_depth (4); raise limits.max_depth in .config/input.yaml"
    );

    set_default_limits(depth(1));
    let error = use_repo_limits(yaml_repo.path()).unwrap_err().to_string();
    assert!(
        error.ends_with(
            "exceeds max_depth (1); raise max_depth in the tool's process default, \
             which reads .config/input.yaml"
        ),
        "{error}"
    );
    set_default_limits(Limits::NONE);

    let toml_repo = suite.scenario("toml-under-yaml-registry");
    toml_repo.file(
        REPO_FILE,
        indoc! {"
            [limits]
            max_depth = 80
        "},
    );
    set_default_formats(Formats::empty().add(&YAML));
    let loosened = use_repo_limits(toml_repo.path()).unwrap();
    set_default_formats(Formats::builtin());
    assert_eq!(loosened.len(), 1);
    assert_eq!(
        loosened[0].to_string(),
        ".config/input.toml raises max_depth to 80, above the default 64"
    );

    let empty = suite.scenario("empty");
    assert_eq!(use_repo_limits(empty.path()).unwrap(), []);
    assert_eq!(
        yaml_loosened[0].to_string(),
        ".config/input.yaml raises max_depth to 128, above the default 64"
    );
    let error = deep.limits(depth(4)).parse::<IgnoredAny>().unwrap_err();
    assert_eq!(
        error.problems[0].message,
        "exceeds max_depth (4); raise limits.max_depth in .config/input.toml"
    );
}
