//! Non-TTY stderr error rendering (`CTC-090`) and plain piped handles
//! (`CTC-061`).

use std::iter;

use anyhow::bail;
use ctl_core::prelude::*;
use serde::Serialize;

use crate::common::child;

const CHILD: child::Scope =
    child::Scope::new("CTL_CORE_STDERR_AND_HANDLE_CHILD", "stderr_and_handle");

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
    Create,
    Fail,
}

#[derive(Serialize)]
struct Created {
    id: String,
    detail: String,
}

impl Present for Created {
    fn present(&self) -> Document {
        Document::new().notice(Notice::new(
            NoticeLevel::Success,
            format!("created {} ({})", self.id, self.detail),
        ))
    }

    fn handle(&self) -> Option<&str> {
        Some(&self.id)
    }
}

fn long_error() -> String {
    "failed to load configuration across alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi".to_owned()
}

fn run(args: &[&str], explicit_width: Option<u16>) -> ExitCode {
    App::<Toy>::new("toy")
        .view(move |cli| {
            explicit_width.map_or_else(|| cli.output.view(), |width| cli.output.view().width(width))
        })
        .run_from(
            iter::once("toy").chain(args.iter().copied()),
            |cli| match cli.command {
                Cmd::Create => Ok(Created {
                    id: "box-abc123".to_owned(),
                    detail: "ready on host".to_owned(),
                }),
                Cmd::Fail => bail!("{}", long_error()),
            },
        )
}

#[test]
fn piped_stderr_error_does_not_wrap_at_80_columns() {
    let Some(output) =
        child::in_child(CHILD, "piped_stderr_error_does_not_wrap_at_80_columns", &[])
    else {
        assert_eq!(child::case(|| run(&["fail"], None)), ExitCode::FAILURE);
        return;
    };
    let stderr = String::from_utf8_lossy(&output.stderr);
    let expected = format!("toy: {}", long_error());
    assert_eq!(stderr.lines().collect::<Vec<_>>(), [expected.as_str()]);
}

#[test]
fn explicit_width_still_wraps_stderr_error() {
    let Some(output) = child::in_child(CHILD, "explicit_width_still_wraps_stderr_error", &[])
    else {
        assert_eq!(child::case(|| run(&["fail"], Some(40))), ExitCode::FAILURE);
        return;
    };
    let stderr = String::from_utf8_lossy(&output.stderr);
    let lines: Vec<&str> = stderr.lines().collect();
    assert!(lines.len() > 1, "expected wrapped stderr lines: {stderr}");
    assert!(
        lines.iter().all(|line| line.chars().count() <= 40),
        "expected every line within 40 cells: {lines:?}"
    );
}

#[test]
fn piped_default_prints_handle_plain_under_forced_color() {
    let Some(output) = child::in_child(
        CHILD,
        "piped_default_prints_handle_plain_under_forced_color",
        &[("CLICOLOR_FORCE", "1"), ("FORCE_COLOR", "3")],
    ) else {
        assert_eq!(
            child::case(|| run(&["--color", "always", "create"], None)),
            ExitCode::SUCCESS
        );
        return;
    };
    let stdout = child::case_stdout(&output);
    assert_eq!(stdout, "box-abc123\n");
    assert!(
        !stdout.contains('\u{1b}'),
        "unexpected ESC in handle: {stdout:?}"
    );
}

#[test]
fn explicit_json_format_prints_full_payload_for_handle_result() {
    let Some(output) = child::in_child(
        CHILD,
        "explicit_json_format_prints_full_payload_for_handle_result",
        &[("CLICOLOR_FORCE", "1")],
    ) else {
        assert_eq!(
            child::case(|| run(&["--json", "create"], None)),
            ExitCode::SUCCESS
        );
        return;
    };
    let stdout = child::case_stdout(&output);
    let parsed: serde_json::Value =
        serde_json::from_str(&stdout).expect("valid JSON handle payload");
    assert_eq!(parsed["id"], "box-abc123");
    assert_eq!(parsed["detail"], "ready on host");
}

#[test]
fn terminal_default_and_explicit_pretty_preserve_decorated_output() {
    let created = Created {
        id: "box-abc123".to_owned(),
        detail: "ready".to_owned(),
    };
    let tty_view = View::requested(None, ColorMode::Never)
        .resolve(&Formats::builtin(), true)
        .expect("resolve terminal default");
    let tty_captured = tty_view.capture(&created).expect("capture terminal output");
    assert_eq!(tty_captured.stream(), Destination::Stdout);
    assert_ne!(tty_captured.text(), "box-abc123\n");

    let explicit_pretty_piped = View::requested(Some(FormatName::PRETTY), ColorMode::Never)
        .resolve(&Formats::builtin(), false)
        .expect("resolve explicit pretty piped");
    let explicit_captured = explicit_pretty_piped
        .capture(&created)
        .expect("capture explicit pretty piped output");
    assert_eq!(explicit_captured.stream(), Destination::Stdout);
    assert_eq!(explicit_captured.text(), tty_captured.text());

    let piped_view = View::requested(None, ColorMode::Always)
        .resolve(&Formats::builtin(), false)
        .expect("resolve piped default");
    let piped_captured = piped_view.capture(&created).expect("capture piped handle");
    assert_eq!(piped_captured.stream(), Destination::Stdout);
    assert_eq!(piped_captured.text(), "box-abc123\n");

    let quiet_piped = View::requested(None, ColorMode::Never)
        .quiet(true)
        .resolve(&Formats::builtin(), false)
        .expect("resolve quiet piped default");
    let quiet_captured = quiet_piped.capture(&created).expect("capture quiet output");
    assert_eq!(quiet_captured.stream(), Destination::None);
    assert_eq!(quiet_captured.text(), "");

    let requested = View::requested(Some(FormatName::JSON), ColorMode::Never);
    let unset = View::requested(None, ColorMode::Never);
    assert_ne!(tty_view, piped_view);
    assert_ne!(requested, unset);
    let choice_kind = |view: &View| {
        let debug = format!("{view:?}");
        let (_, after) = debug.split_once(r#"choice: ""#).expect("choice field");
        let (kind, _) = after.split_once('"').expect("closing quote");
        kind.to_owned()
    };
    assert_eq!(
        [&tty_view, &explicit_pretty_piped, &requested, &unset].map(choice_kind),
        ["defaulted", "named", "requested", "unset"]
    );
}
