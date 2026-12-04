//! One typed model across pretty, colorless, and JSON.
#![allow(
    missing_docs,
    reason = "an integration test crate has no public API to document"
)]
#![cfg(feature = "view")]

use std::process::ExitCode;

use ctl_core::format::{JSON, PRETTY};
use ctl_core::{
    ColorMode, Destination, Document, Envelope, ErrorBody, Fields, JsonLayout, Outcome, Present,
    View,
};
use serde::Serialize;

#[derive(Serialize)]
struct Status {
    pending: usize,
    failed: bool,
}

impl Present for Status {
    fn present(&self) -> Document {
        Document::new().fields(Fields::new().row("pending", self.pending.to_string()))
    }

    fn outcome(&self) -> Outcome {
        if self.failed {
            Outcome::Error
        } else {
            Outcome::Success
        }
    }

    fn exit_code(&self) -> u8 {
        if self.failed { 2 } else { 0 }
    }
}

#[test]
fn same_model_feeds_pretty_and_json() {
    let status = Status {
        pending: 2,
        failed: false,
    };
    let pretty = View::new(&PRETTY, ColorMode::Never)
        .width(60)
        .capture(&status)
        .unwrap();
    let json = View::new(&JSON, ColorMode::Always)
        .capture(&status)
        .unwrap();

    assert_eq!(pretty.stream(), Destination::Stdout);
    assert!(pretty.text().contains("pending"));
    assert!(pretty.text().contains('2'));
    assert!(!pretty.text().contains('\u{1b}'));
    assert_eq!(json.stream(), Destination::Stdout);
    assert_eq!(
        json.text(),
        // ast-grep-ignore: no-escaped-newline -- TODO(CTC-075)
        "{\n  \"pending\": 2,\n  \"failed\": false\n}\n"
    );
    assert!(!json.text().contains('\u{1b}'));
}

#[test]
fn error_pretty_uses_stderr_and_failure_exit() {
    let status = Status {
        pending: 1,
        failed: true,
    };
    let captured = View::new(&PRETTY, ColorMode::Never)
        .width(60)
        .capture(&status)
        .unwrap();
    assert_eq!(captured.stream(), Destination::Stderr);
    assert_eq!(captured.exit_code(), ExitCode::from(2));
}

#[test]
fn error_json_uses_stderr_and_its_exit() {
    let status = Status {
        pending: 1,
        failed: true,
    };
    let captured = View::new(&JSON, ColorMode::Always)
        .capture(&status)
        .unwrap();
    assert_eq!(captured.stream(), Destination::Stderr);
    assert_eq!(captured.exit_code(), ExitCode::from(2));
    assert!(!captured.text().contains('\u{1b}'));
}

#[test]
fn quiet_suppresses_only_successful_pretty_output() {
    let success = Status {
        pending: 0,
        failed: false,
    };
    let failure = Status {
        pending: 1,
        failed: true,
    };
    let quiet_pretty = View::new(&PRETTY, ColorMode::Never)
        .quiet(true)
        .capture(&success)
        .unwrap();
    let quiet_error = View::new(&PRETTY, ColorMode::Never)
        .quiet(true)
        .width(60)
        .capture(&failure)
        .unwrap();
    let quiet_json = View::new(&JSON, ColorMode::Never)
        .quiet(true)
        .capture(&success)
        .unwrap();

    assert_eq!(quiet_pretty.stream(), Destination::None);
    assert_eq!(quiet_pretty.bytes(), b"");
    assert_eq!(quiet_error.stream(), Destination::Stderr);
    assert_ne!(quiet_error.bytes(), b"");
    assert_eq!(quiet_json.stream(), Destination::Stdout);
    assert_ne!(quiet_json.bytes(), b"");
}

#[test]
fn envelope_ok_tag() {
    let json = serde_json::to_value(Envelope::ok("demo")).unwrap();
    assert_eq!(json["status"], "ok");
    assert_eq!(json["schema_version"], 1);
}

#[test]
fn envelope_err_tag() {
    let json = serde_json::to_value(Envelope::<()>::err(ErrorBody::new("toy", "nope"))).unwrap();
    assert_eq!(json["status"], "err");
    assert_eq!(json["error"]["bin"], "toy");
}

#[test]
fn pretty_json_is_indented_and_never_colored() {
    let status = Status {
        pending: 2,
        failed: false,
    };
    let json = View::new(&JSON, ColorMode::Always)
        .json_layout(JsonLayout::Pretty)
        .capture(&status)
        .unwrap();
    assert_eq!(
        json.text(),
        // ast-grep-ignore: no-escaped-newline -- TODO(CTC-075)
        "{\n  \"pending\": 2,\n  \"failed\": false\n}\n"
    );
    assert!(!json.text().contains('\u{1b}'));
}
