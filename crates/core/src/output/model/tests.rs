use indoc::indoc;

use super::{Envelope, ErrorBody, InputProblem, ParseFailure, SCHEMA_VERSION};

#[test]
fn ok_envelope_roundtrip() {
    let env = Envelope::ok("demo");
    let json = serde_json::to_string(&env).unwrap();
    assert!(json.contains(r#""schema_version":1"#));
    let back: Envelope<String> = serde_json::from_str(&json).unwrap();
    assert_eq!(back, Envelope::ok("demo".to_owned()));
    assert_eq!(SCHEMA_VERSION, 1);
}

#[test]
fn err_envelope_shape() {
    let env = Envelope::<()>::err(ErrorBody::new("toy", "missing token"));
    let json = serde_json::to_string_pretty(&env).unwrap();
    let expected = indoc! {r#"
        {
          "status": "err",
          "schema_version": 1,
          "error": {
            "bin": "toy",
            "message": "missing token"
          }
        }
    "#};
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    let expect: serde_json::Value = serde_json::from_str(expected).unwrap();
    assert_eq!(value, expect);
}

#[test]
fn a_kind_joins_the_error_and_reads_back() {
    let body = ErrorBody::new("toy", "no such box").kind("not_found");
    let json = serde_json::to_value(Envelope::<()>::err(body.clone())).unwrap();
    assert_eq!(json["error"]["kind"], "not_found");
    let back: ErrorBody = serde_json::from_value(json["error"].clone()).unwrap();
    assert_eq!(back, body);
    let without: ErrorBody = serde_json::from_str(r#"{"bin":"toy","message":"failed"}"#).unwrap();
    assert_eq!(without.kind, None);
}

#[test]
fn each_new_field_is_left_out_when_empty() {
    let json = serde_json::to_value(ErrorBody::new("toy", "failed")).unwrap();
    assert_eq!(json, serde_json::json!({"bin": "toy", "message": "failed"}));
    let body = ErrorBody::new("toy", "failed")
        .causes(Vec::<String>::new())
        .problems([InputProblem::new("app.yaml", "bad")])
        .parse(ParseFailure::new("unknown_argument"));
    let json = serde_json::to_value(body).unwrap();
    assert_eq!(
        json,
        serde_json::json!({
            "bin": "toy",
            "message": "failed",
            "problems": [{"input": "app.yaml", "message": "bad"}],
            "parse": {"reason": "unknown_argument"},
        })
    );
}

#[test]
fn each_new_field_serializes_and_reads_back() {
    let body = ErrorBody::new("toy", "reading config")
        .kind("usage")
        .causes(["no such file", "permission denied"])
        .problems([InputProblem::new("app.yaml", "unknown field")
            .line(2)
            .column(1)
            .field("bogus")])
        .usage("toy show [OPTIONS] <ID>")
        .parse(
            ParseFailure::new("invalid_value")
                .argument("--format <FORMAT>")
                .value("xml")
                .valid_values(["pretty", "json"])
                .suggested_values(["json"])
                .conflicts_with(["--json"])
                .tips(["pass it after --"]),
        );
    let json = serde_json::to_value(&body).unwrap();
    assert_eq!(
        json,
        serde_json::json!({
            "bin": "toy",
            "message": "reading config",
            "kind": "usage",
            "causes": ["no such file", "permission denied"],
            "problems": [{
                "input": "app.yaml",
                "line": 2,
                "column": 1,
                "field": "bogus",
                "message": "unknown field",
            }],
            "usage": "toy show [OPTIONS] <ID>",
            "parse": {
                "reason": "invalid_value",
                "argument": "--format <FORMAT>",
                "value": "xml",
                "valid_values": ["pretty", "json"],
                "suggested_values": ["json"],
                "conflicts_with": ["--json"],
                "tips": ["pass it after --"],
            },
        })
    );
    assert_eq!(serde_json::from_value::<ErrorBody>(json).unwrap(), body);
}

#[test]
fn the_text_a_person_reads_stays_out_of_json() {
    let text = indoc! {"
        failed

        Usage: toy"};
    let body = ErrorBody::new("toy", "failed").with_text(text);
    assert_eq!(body.text(), Some(text));
    let json = serde_json::to_value(&body).unwrap();
    assert_eq!(json, serde_json::json!({"bin": "toy", "message": "failed"}));
    assert_eq!(
        serde_json::from_value::<ErrorBody>(json).unwrap().text(),
        None
    );
}
