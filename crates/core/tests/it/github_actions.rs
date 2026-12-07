//! GitHub Actions `$GITHUB_OUTPUT` writer and automatic top-level `App`
//! `::error::` annotations (`CTC-085`).

use std::iter;

use anyhow::bail;
use ctl_core::fixture::Suite;
use ctl_core::format::CSV;
use ctl_core::github_actions::{OutputWriter, format_error_annotation, is_github_actions_value};
use ctl_core::prelude::*;
use indoc::{formatdoc, indoc};
use serde::Serialize;

use crate::common::child;

const CHILD: child::Scope = child::Scope::new("CTL_CORE_GITHUB_ACTIONS_CHILD", "github_actions");

#[derive(Parser)]
#[command(name = "toy", version = "1.0.0", about = "toy")]
struct Toy {
    #[command(flatten)]
    output: OutputArgs,
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    Ok,
    Fail,
}

#[derive(Serialize)]
struct Done {
    status: String,
}

impl Present for Done {
    fn present(&self) -> Document {
        Document::new().paragraph(self.status.as_str())
    }
}

fn run(args: &[&str]) -> ExitCode {
    App::<Toy>::new("toy")
        .formats(Formats::builtin().add(&CSV))
        .view(|cli| cli.output.view())
        .run_from(
            iter::once("toy").chain(args.iter().copied()),
            |cli| match cli.command {
                Cmd::Ok => Ok(Done {
                    status: "ok".to_owned(),
                }),
                Cmd::Fail => bail!("release failed: 100% blocked"),
            },
        )
}

#[test]
fn output_writer_renders_single_line_and_special_characters() {
    let mut writer = OutputWriter::new();
    assert!(writer.is_empty());
    writer
        .set("tag", "v1.2.3")
        .expect("valid name")
        .set_bool("pending", true)
        .expect("valid bool")
        .set("quoted", r#"a="b" $HOME 100% 'c'"#)
        .expect("valid special chars")
        .set("matrix", r#"{"include":[{"target":"x86_64"}]}"#)
        .expect("valid json string");
    assert_eq!(writer.len(), 4);
    assert_eq!(
        writer.render(),
        indoc! {r#"
            tag=v1.2.3
            pending=true
            quoted=a="b" $HOME 100% 'c'
            matrix={"include":[{"target":"x86_64"}]}
        "#}
    );
}

#[test]
fn output_writer_uses_collision_free_delimiter_for_multiline_values() {
    let mut writer = OutputWriter::new();
    let notes = indoc! {"
        line one
        line two"};
    let collision = format!(
        "before{lf}CTL_CORE_EOF{lf}after{cr}{lf}CTL_CORE_EOF_1",
        cr = '\r',
        lf = '\n'
    );
    writer
        .set("notes", notes)
        .expect("valid multiline")
        .set("collision", collision)
        .expect("valid collision");
    let expected = formatdoc! {"
        notes<<CTL_CORE_EOF
        line one
        line two
        CTL_CORE_EOF
        collision<<CTL_CORE_EOF_2
        before
        CTL_CORE_EOF
        after{cr}
        CTL_CORE_EOF_1
        CTL_CORE_EOF_2
    ", cr = '\r'};
    assert_eq!(writer.render(), expected);
}

#[test]
fn output_writer_rejects_invalid_names() {
    let mut writer = OutputWriter::new();
    let newline_name = format!("a{}b", '\n');
    let invalid = [
        "",
        " leading",
        "trailing ",
        "a=b",
        "foo<<EOF",
        newline_name.as_str(),
        "a\rb",
        "a\0b",
    ];
    for bad in invalid {
        let err = writer.set(bad, "ok").expect_err("invalid output name");
        assert_eq!(err.name(), bad);
        assert_ne!(err.reason(), "");
    }
    assert!(writer.is_empty());
}

#[test]
fn output_writer_appends_cleanly_to_existing_unterminated_file() {
    let suite = Suite::new("github-actions-output");
    let root = suite.scenario("unterminated");
    let path = root.file("github_output.txt", "existing=1");

    let mut writer = OutputWriter::new();
    writer
        .set("next", "two")
        .expect("valid name")
        .set_bool("ready", false)
        .expect("valid bool");
    writer.append_to(&path).expect("append to fixture");

    assert_eq!(
        root.read("github_output.txt"),
        indoc! {"
            existing=1
            next=two
            ready=false
        "}
    );
}

#[test]
fn format_error_annotation_escapes_command_properties_and_data() {
    assert_eq!(
        format_error_annotation(Some("ver:ctl,100%"), "50% failed\r\nline two"),
        "::error title=ver%3Actl%2C100%25::50%25 failed%0D%0Aline two\n"
    );
    assert_eq!(
        format_error_annotation(None, "plain failure"),
        "::error::plain failure\n"
    );
    assert!(is_github_actions_value(Some("true")));
    assert!(is_github_actions_value(Some(" TRUE ")));
    assert!(!is_github_actions_value(Some("false")));
    assert!(!is_github_actions_value(None));
}

#[test]
fn app_emits_error_annotation_when_github_actions_is_true() {
    let Some(output) = child::in_child(
        CHILD,
        "app_emits_error_annotation_when_github_actions_is_true",
        &[("GITHUB_ACTIONS", "true")],
    ) else {
        assert_eq!(child::case(|| run(&["fail"])), ExitCode::FAILURE);
        return;
    };
    assert_eq!(child::case_stdout(&output), "");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        stderr,
        indoc! {"
            toy: release failed: 100% blocked
            ::error title=toy::release failed: 100%25 blocked
        "}
    );
}

#[test]
fn app_omits_error_annotation_when_github_actions_is_unset() {
    let Some(output) = child::in_child(
        CHILD,
        "app_omits_error_annotation_when_github_actions_is_unset",
        &[],
    ) else {
        assert_eq!(child::case(|| run(&["fail"])), ExitCode::FAILURE);
        return;
    };
    assert_eq!(child::case_stdout(&output), "");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(stderr, "toy: release failed: 100% blocked\n");
}

#[test]
fn app_json_failure_does_not_pollute_stdout_or_json_stderr_in_github_actions() {
    let Some(output) = child::in_child(
        CHILD,
        "app_json_failure_does_not_pollute_stdout_or_json_stderr_in_github_actions",
        &[("GITHUB_ACTIONS", "true")],
    ) else {
        assert_eq!(child::case(|| run(&["--json", "fail"])), ExitCode::FAILURE);
        return;
    };
    assert_eq!(child::case_stdout(&output), "");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let parsed: serde_json::Value =
        serde_json::from_str(&stderr).expect("stderr stays valid JSON under GITHUB_ACTIONS=true");
    assert_eq!(parsed["status"], "err");
    assert_eq!(parsed["error"]["message"], "release failed: 100% blocked");
}

#[test]
fn app_non_json_machine_format_omits_error_annotation_in_github_actions() {
    let Some(output) = child::in_child(
        CHILD,
        "app_non_json_machine_format_omits_error_annotation_in_github_actions",
        &[("GITHUB_ACTIONS", "true")],
    ) else {
        assert_eq!(
            child::case(|| run(&["--format", "csv", "fail"])),
            ExitCode::FAILURE
        );
        return;
    };
    assert_eq!(child::case_stdout(&output), "");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(stderr, "toy: release failed: 100% blocked\n");
}
