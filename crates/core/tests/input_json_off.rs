//! A build with `input-yaml` alone reads no JSON, JSONC, or TOML: files with
//! those extensions are refused, naming the feature each one needs.
//! `test:input-json-off` runs this file with `input-yaml` alone.
#![allow(
    missing_docs,
    reason = "an integration test crate has no public API to document"
)]
#![cfg(all(
    feature = "input-yaml",
    not(feature = "input-json"),
    not(feature = "input-jsonc"),
    not(feature = "input-toml")
))]

use std::path::Path;

use ctl_core::input::{Formats, Input};

#[test]
fn disabled_format_extensions_name_the_feature_they_need() {
    for (file, ext, feature) in [
        ("app.json", ".json", "input-json"),
        ("app.jsonc", ".jsonc", "input-jsonc"),
        ("app.toml", ".toml", "input-toml"),
    ] {
        let error = Input::open(Path::new(file)).unwrap_err();
        assert_eq!(error.problems.len(), 1, "{error}");
        assert_eq!(error.problems[0].line, None);
        assert_eq!(
            error.problems[0].message,
            format!("`{ext}` needs ctl-core's {feature} feature; name the file *.yaml or *.yml")
        );
    }
}

#[test]
fn the_builtin_registry_holds_only_yaml() {
    let formats = Formats::builtin();
    assert_eq!(formats.names().collect::<Vec<_>>(), ["yaml"]);
    assert!(formats.get("json").is_none());
    assert!(formats.get("jsonc").is_none());
    assert!(formats.get("toml").is_none());
}
