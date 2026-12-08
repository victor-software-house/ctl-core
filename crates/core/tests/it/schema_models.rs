//! schemars output for the public enums / envelope and the declarative
//! `ctl_core::schema` registry.

use std::error::Error as _;
use std::fs;
use std::path::Path;

use ctl_core::schema::{
    Indent, KeyOrder, SchemaError, SchemaGenerator, SchemaRegistry, SchemaSpec, SchemaStatus,
};
use ctl_core::{ColorMode, Envelope, ErrorBody};
use ctl_fixture::Suite;
use schemars::schema_for;
use serde_json::{Value, json};

#[rstest::rstest]
#[case::auto("auto")]
#[case::always("always")]
#[case::never("never")]
fn color_schema_lists_modes(#[case] token: &str) {
    let text = serde_json::to_string(&schema_for!(ColorMode)).unwrap();
    assert!(text.contains(token), "{text}");
}

#[test]
fn error_body_schema_leaves_the_kind_optional() {
    let schema = serde_json::to_value(schema_for!(ErrorBody)).unwrap();
    assert!(schema["properties"]["kind"].is_object(), "{schema}");
    assert_eq!(schema["required"], json!(["bin", "message"]));
}

#[rstest::rstest]
#[case::causes("causes")]
#[case::problems("problems")]
#[case::usage("usage")]
#[case::parse("parse")]
fn error_body_schema_lists_optional_parts(#[case] part: &str) {
    let schema = serde_json::to_value(schema_for!(ErrorBody)).unwrap();
    assert!(schema["properties"][part].is_object(), "{part}: {schema}");
}

#[test]
fn error_body_schema_defs_require_minimum_fields() {
    let schema = serde_json::to_value(schema_for!(ErrorBody)).unwrap();
    let defs = &schema["$defs"];
    assert_eq!(
        defs["InputProblem"]["required"],
        json!(["input", "message"])
    );
    assert_eq!(defs["ParseFailure"]["required"], json!(["reason"]));
    assert_eq!(defs["Suggestion"]["required"], json!(["value", "command"]));
}

#[rstest::rstest]
#[case::argument("argument")]
#[case::missing("missing")]
#[case::value("value")]
#[case::valid_values("valid_values")]
#[case::subcommand("subcommand")]
#[case::valid_subcommands("valid_subcommands")]
#[case::suggested_arguments("suggested_arguments")]
#[case::suggested_values("suggested_values")]
#[case::suggested_subcommands("suggested_subcommands")]
#[case::suggested_commands("suggested_commands")]
#[case::conflicts_with("conflicts_with")]
#[case::actual_values("actual_values")]
#[case::expected_values("expected_values")]
#[case::min_values("min_values")]
#[case::trailing_argument("trailing_argument")]
#[case::tips("tips")]
#[case::notes("notes")]
#[case::suggestions("suggestions")]
fn parse_failure_schema_lists_optional_part(#[case] part: &str) {
    let schema = serde_json::to_value(schema_for!(ErrorBody)).unwrap();
    let defs = &schema["$defs"];
    assert!(
        defs["ParseFailure"]["properties"][part].is_object(),
        "{part}: {schema}"
    );
}

#[test]
fn envelope_schema_exists() {
    let text = serde_json::to_string(&schema_for!(Envelope<String>)).unwrap();
    let parsed: Value = serde_json::from_str(&text).expect("envelope schema is valid JSON");
    assert!(
        parsed.get("title").is_some() || parsed.get("properties").is_some(),
        "{text}"
    );
}

#[test]
fn spec_renders_deterministic_draft_2020_12_canonical_and_alphabetical() {
    let spec = SchemaSpec::of::<ErrorBody>("error-body", "schema/error-body.schema.json")
        .with_id("https://example.invalid/error-body.schema.json")
        .with_title("Structured error body")
        .with_transform(|schema| {
            schema.insert("x-owner".to_owned(), json!("ctl-core"));
        });

    let first = spec.render_json().unwrap();
    let second = spec.render_json().unwrap();
    assert_eq!(first, second);
    assert!(first.ends_with('\n'));

    let parsed: Value = serde_json::from_str(&first).unwrap();
    assert_eq!(
        parsed["$schema"],
        json!("https://json-schema.org/draft/2020-12/schema")
    );
    assert_eq!(
        parsed["$id"],
        json!("https://example.invalid/error-body.schema.json")
    );
    assert_eq!(parsed["title"], json!("Structured error body"));
    assert_eq!(parsed["x-owner"], json!("ctl-core"));

    // Canonical keyword order places `$schema` ahead of `$defs`.
    let schema_pos = first.find(r#""$schema""#).unwrap();
    let defs_pos = first.find(r#""$defs""#).unwrap();
    assert!(schema_pos < defs_pos, "{first}");

    // Alphabetical key order with tab indentation places `$defs` first.
    let tabbed = SchemaSpec::from_fn("tabbed", "schema/tabbed.schema.json", || {
        SchemaGenerator::default().into_root_schema_for::<ErrorBody>()
    })
    .with_indent(Indent::Tab)
    .with_key_order(KeyOrder::Alphabetical)
    .render_json()
    .unwrap();
    assert_eq!(tabbed.lines().nth(1), Some("\t\"$defs\": {"), "{tabbed}");
    let alpha_defs = tabbed.find(r#""$defs""#).unwrap();
    let alpha_schema = tabbed.find(r#""$schema""#).unwrap();
    assert!(alpha_defs < alpha_schema, "{tabbed}");
}

#[test]
fn registry_writes_and_detects_missing_and_drifted_schemas() {
    let suite = Suite::new("schema");
    let root = suite.scenario("lifecycle");

    let registry = SchemaRegistry::new()
        .register(
            SchemaSpec::of::<ErrorBody>("error-body", "schema/error-body.schema.json")
                .with_id("https://example.invalid/error-body.schema.json"),
        )
        .register(SchemaSpec::of::<ColorMode>(
            "color",
            "schema/color.schema.json",
        ));

    assert_eq!(registry.specs().len(), 2);
    assert_eq!(
        registry.get("error-body").unwrap().committed_path(),
        Path::new("schema/error-body.schema.json")
    );

    // Before writing, both schemas report Missing.
    let missing_report = registry.check_all(root.path()).unwrap();
    assert!(!missing_report.is_clean());
    assert_eq!(missing_report.issues().count(), 2);
    assert!(matches!(
        missing_report.statuses()[0],
        SchemaStatus::Missing { name: _, path: _ }
    ));
    let missing_err = registry.assert_no_drift(root.path()).unwrap_err();
    assert!(matches!(missing_err, SchemaError::Drift(_)));

    // After writing, check_all and assert_no_drift pass cleanly.
    let written = registry.write_all(root.path()).unwrap();
    assert_eq!(written.len(), 2);
    assert!(registry.check_all(root.path()).unwrap().is_clean());
    registry.assert_no_drift(root.path()).unwrap();

    // Mutating one committed file surfaces exact first differing line.
    let color_path = root.path().join("schema/color.schema.json");
    let original = fs::read_to_string(&color_path).unwrap();
    let mutated = original.replacen("ColorMode", "StaleTitle", 1);
    assert_ne!(original, mutated);
    root.file("schema/color.schema.json", &mutated);

    let drift_report = registry.check_all(root.path()).unwrap();
    assert!(!drift_report.is_clean());
    assert_eq!(drift_report.issues().count(), 1);
    let drifted = drift_report.issues().next().unwrap();
    assert!(matches!(
        drifted,
        SchemaStatus::Drifted {
            name,
            path: _,
            first_diff_line,
            expected_line,
            actual_line,
        } if name == "color"
            && *first_diff_line >= 1
            && expected_line != actual_line
    ));
    let err = registry.assert_no_drift(root.path()).unwrap_err();
    assert!(matches!(err, SchemaError::Drift(report) if report == drift_report));

    // CRLF line endings report drift on line 1 instead of trailing-newline
    // mismatch.
    let crlf_ending = String::from_iter(['\r', '\n']);
    let crlf = original.replace('\n', &crlf_ending);
    root.file("schema/color.schema.json", &crlf);
    let crlf_report = registry.check_all(root.path()).unwrap();
    let crlf_status = crlf_report.issues().next().unwrap();
    assert!(matches!(
        crlf_status,
        SchemaStatus::Drifted {
            name,
            path: _,
            first_diff_line: 1,
            expected_line: _,
            actual_line,
        } if name == "color" && actual_line.ends_with("<CRLF>")
    ));
}

#[test]
fn registry_rejects_duplicate_names_and_paths() {
    let suite = Suite::new("schema-dups");
    let root = suite.scenario("dups");

    let dup_name = SchemaRegistry::new()
        .register(SchemaSpec::of::<ColorMode>("same", "a.json"))
        .register(SchemaSpec::of::<ColorMode>("same", "b.json"));
    assert!(matches!(
        dup_name.check_all(root.path()),
        Err(SchemaError::DuplicateName { name }) if name == "same"
    ));

    let dup_path = SchemaRegistry::new()
        .register(SchemaSpec::of::<ColorMode>("first", "schema/shared.json"))
        .register(SchemaSpec::of::<ColorMode>(
            "second",
            "./schema/sub/../shared.json",
        ));
    assert!(matches!(
        dup_path.write_all(root.path()),
        Err(SchemaError::DuplicatePath { path: _ })
    ));
}

#[test]
fn schema_accessors_and_report_formatting() {
    let suite = Suite::new("schema-edges");
    let root = suite.scenario("edges");

    let spec = SchemaSpec::of::<ColorMode>("color", "schema/color.schema.json")
        .with_id("https://example.invalid/color.schema.json")
        .with_title("Color")
        .with_indent(Indent::Spaces(4))
        .with_key_order(KeyOrder::Alphabetical);
    assert_eq!(spec.name(), "color");
    assert_eq!(spec.committed_path(), Path::new("schema/color.schema.json"));
    assert_eq!(spec.id(), Some("https://example.invalid/color.schema.json"));
    assert_eq!(spec.title(), Some("Color"));
    assert_eq!(spec.indent(), Indent::Spaces(4));
    assert_eq!(spec.key_order(), KeyOrder::Alphabetical);
    assert!(format!("{spec:?}").starts_with("SchemaSpec {"));

    let mut registry = SchemaRegistry::new();
    let _ = registry.push(spec);
    assert_eq!(registry.specs().len(), 1);

    // Missing report formatting and SchemaStatus accessors.
    let expected_path = root.path().join("schema/color.schema.json");
    let missing = registry.check_all(root.path()).unwrap();
    assert_eq!(missing.statuses()[0].name(), "color");
    assert_eq!(missing.statuses()[0].path(), expected_path);
    assert_eq!(
        missing.to_string(),
        format!(
            "schema drift detected:{nl}  - color: missing file {}{nl}",
            expected_path.display(),
            nl = '\n'
        )
    );

    // Clean report formatting and SchemaStatus accessors.
    let _ = registry.write_all(root.path()).unwrap();
    let clean = registry.check_all(root.path()).unwrap();
    assert!(clean.statuses()[0].is_current());
    assert_eq!(clean.statuses()[0].name(), "color");
    assert_eq!(clean.statuses()[0].path(), expected_path);
    assert_eq!(clean.to_string(), "all 1 schema(s) match committed bytes");

    // SchemaError Display + Error::source coverage.
    let dup_name_err = SchemaRegistry::new()
        .register(SchemaSpec::of::<ColorMode>("dup", "a.json"))
        .register(SchemaSpec::of::<ColorMode>("dup", "b.json"))
        .check_all(root.path())
        .unwrap_err();
    assert_eq!(
        dup_name_err.to_string(),
        "duplicate schema registration name 'dup'"
    );
    assert!(dup_name_err.source().is_none());

    let dup_path_err = SchemaRegistry::new()
        .register(SchemaSpec::of::<ColorMode>("a", "../shared.json"))
        .register(SchemaSpec::of::<ColorMode>("b", "../sub/../shared.json"))
        .check_all(root.path())
        .unwrap_err();
    assert_eq!(
        dup_path_err.to_string(),
        "duplicate schema committed path '../sub/../shared.json'"
    );
    assert!(dup_path_err.source().is_none());

    // Checking a directory path and writing beneath a regular file both
    // produce SchemaError::Io with an underlying io::Error source.
    root.file("as-dir/marker", "");
    let io_err = SchemaSpec::of::<ColorMode>("dir", "as-dir")
        .check(root.path())
        .unwrap_err();
    assert!(
        io_err
            .to_string()
            .starts_with("I/O failure for schema 'dir'")
    );
    assert!(io_err.source().is_some());

    root.file("not-a-dir", "plain");
    let write_io_err = SchemaSpec::of::<ColorMode>("nested", "not-a-dir/out.json")
        .write_to(root.path())
        .unwrap_err();
    assert!(
        write_io_err
            .to_string()
            .starts_with("I/O failure for schema 'nested'")
    );
    assert!(write_io_err.source().is_some());
}

#[test]
fn schema_diff_edge_cases_and_drift_error_display() {
    let suite = Suite::new("schema-diff-edges");
    let root = suite.scenario("diff-edges");

    let spec = SchemaSpec::of::<ColorMode>("color", "schema/color.schema.json")
        .with_indent(Indent::Spaces(4))
        .with_key_order(KeyOrder::Alphabetical);
    let registry = SchemaRegistry::new().register(spec.clone());
    let expected_path = root.path().join("schema/color.schema.json");
    let rendered = spec.render_json().unwrap();

    // Missing trailing newline.
    let no_newline = rendered.trim_end_matches('\n').to_owned();
    root.file("schema/color.schema.json", &no_newline);
    let report = registry.check_all(root.path()).unwrap();
    let status = report.issues().next().unwrap();
    assert_eq!(status.name(), "color");
    assert_eq!(status.path(), expected_path);
    assert!(matches!(
        status,
        SchemaStatus::Drifted {
            name,
            path: _,
            first_diff_line: _,
            expected_line,
            actual_line,
        } if name == "color" && expected_line == "}" && actual_line == "}<no trailing newline>"
    ));
    assert!(report.to_string().starts_with("schema drift detected:"));

    // Trailing CR without newline.
    let mut cr_only = no_newline;
    cr_only.push('\r');
    root.file("schema/color.schema.json", &cr_only);
    let cr_report = registry.check_all(root.path()).unwrap();
    assert!(matches!(
        cr_report.issues().next().unwrap(),
        SchemaStatus::Drifted {
            name: _,
            path: _,
            first_diff_line: _,
            expected_line: _,
            actual_line,
        } if actual_line == "}<CR><no trailing newline>"
    ));

    // Truncated file reaches <eof> on actual.
    let mut short_with_nl = rendered.lines().next().unwrap().to_owned();
    short_with_nl.push('\n');
    root.file("schema/color.schema.json", &short_with_nl);
    let eof_actual = registry.check_all(root.path()).unwrap();
    assert!(matches!(
        eof_actual.issues().next().unwrap(),
        SchemaStatus::Drifted {
            name: _,
            path: _,
            first_diff_line: 2,
            expected_line: _,
            actual_line,
        } if actual_line == "<eof>"
    ));

    // Extra trailing line reaches <eof> on expected.
    let mut extra_line = rendered;
    extra_line.push_str("extra");
    extra_line.push('\n');
    root.file("schema/color.schema.json", &extra_line);
    let eof_expected = registry.check_all(root.path()).unwrap();
    assert!(matches!(
        eof_expected.issues().next().unwrap(),
        SchemaStatus::Drifted {
            name: _,
            path: _,
            first_diff_line: _,
            expected_line,
            actual_line,
        } if expected_line == "<eof>" && actual_line == "extra"
    ));

    let drift_err = registry.assert_no_drift(root.path()).unwrap_err();
    assert!(drift_err.to_string().starts_with("schema drift detected:"));
    assert!(drift_err.source().is_none());
}
