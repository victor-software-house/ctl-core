//! A command that returns records, run as a child process: each record
//! reaches stdout when the command produces it under `--stream`, and the
//! records are written as one result without it.
//!
//! The toy CLI has `status`, which returns one value, and `events`, which
//! returns a header record and records of an enum tagged with `type`. Its
//! `--mode` picks how the records are produced. A case that talks to the
//! running child, or closes its pipe, goes through `support/live.rs`; the
//! others run once and read the output, as `formats.rs` does.
use std::io::{self, BufRead as _};
use std::num::NonZeroU8;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{iter, process};

use anyhow::anyhow;
use ctl_core::format::{JSON, Output, Sink};
use ctl_core::prelude::*;
use ctl_core::view::{Records, Reply};
use serde::ser::Error as _;
use serde::{Serialize, Serializer};
use serde_json::Value;

use crate::common::child;

mod tabular;

const CHILD: child::Scope = child::Scope::new("CTL_CORE_RECORDS_CHILD", "records");

const YAML_NAME: FormatName = FormatName::new("yaml");

/// A machine format of the CLI's own with no stream form of its own: it
/// writes each record as it writes a whole result.
struct Yaml;

static YAML: Yaml = Yaml;

impl Format for Yaml {
    fn name(&self) -> FormatName {
        YAML_NAME
    }

    fn about(&self) -> &'static str {
        "Prefixed JSON"
    }

    fn write(&self, output: &Output<'_>, sink: &mut Sink<'_>) -> io::Result<()> {
        use std::io::Write as _;

        write!(sink, "yaml:")?;
        serde_json::to_writer(&mut *sink, output.payload())?;
        writeln!(sink)
    }
}

#[derive(Serialize)]
struct Status {
    pending: usize,
    #[serde(skip)]
    failing: bool,
}

impl Present for Status {
    fn present(&self) -> Document {
        let section = |title: &str, key: &str, value: &str| {
            Section::new(
                title,
                Document::new().table(Table::new(["k", "v"]).row([key, value])),
            )
        };
        Document::new()
            .section(section("one", "a", "1"))
            .section(section("two", "b", "2"))
    }

    fn outcome(&self) -> Outcome {
        if self.failing { Outcome::Error } else { Outcome::Success }
    }

    fn exit_code(&self) -> u8 {
        if self.failing { 4 } else { 0 }
    }
}

/// Fails after the `type` field of its record was written, so the writer has
/// a partial line when it fails.
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a field to `serialize_with` by reference"
)]
fn unserializable<S: Serializer>(_: &usize, _: S) -> Result<S::Ok, S::Error> {
    Err(S::Error::custom("the record does not serialize"))
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Event {
    Header {
        total: usize,
    },
    Tick {
        n: usize,
    },
    /// A record whose own outcome is an error and whose exit code is 5.
    Refused {
        n: usize,
    },
    /// A record that is a table of other columns than the others.
    Note {
        text: String,
    },
    /// A record that is fields, so it is no table.
    Detail {
        n: usize,
    },
    /// A record that is a table with no header row.
    Plain {
        n: usize,
    },
    /// A record that is an empty document.
    Empty,
    /// A record that is two adjacent tables of one header.
    Pair {
        n: usize,
    },
    /// A record that is a table whose row has more cells than its header.
    Wide {
        n: usize,
    },
    /// A record that is a paragraph.
    Aside,
    /// A record that is a heading.
    Title,
    /// A record that is a heading with no text.
    Hollow,
    /// A record that is a section, with a title and no body.
    Titled,
    /// A record that fails half way through its serialization.
    Broken {
        #[serde(serialize_with = "unserializable")]
        n: usize,
    },
}

/// A one-row table, with the same headers for every record that uses it, so
/// the collected records merge into one table.
fn counted(kind: &str, count: usize) -> Document {
    Document::new().table(Table::new(["type", "n"]).row([kind.to_owned(), count.to_string()]))
}

impl Present for Event {
    fn present(&self) -> Document {
        match self {
            Self::Header { total } => counted("header", *total),
            Self::Tick { n } => counted("tick", *n),
            Self::Refused { n } => counted("refused", *n),
            Self::Broken { n } => counted("broken", *n),
            Self::Note { text } => {
                Document::new().table(Table::new(["type", "text"]).row(["note", text.as_str()]))
            }
            Self::Detail { n } => {
                Document::new().fields(Fields::new().row("detail", n.to_string()))
            }
            Self::Plain { n } => Document::new().table(
                Table::headless([Column::untitled(), Column::untitled()])
                    .row(("plain", n.to_string())),
            ),
            Self::Empty => Document::new(),
            Self::Pair { n } => {
                let kind = |kind: &str| Table::new(["type", "n"]).row((kind, n.to_string()));
                Document::new().table(kind("first")).table(kind("second"))
            }
            Self::Wide { n } => Document::new().table(Table::dynamic(["type", "n"]).row([
                "wide".to_owned(),
                n.to_string(),
                "extra".to_owned(),
            ])),
            Self::Aside => Document::new().paragraph("aside"),
            Self::Title => Document::new().heading("aside"),
            Self::Hollow => Document::new().heading(""),
            Self::Titled => Document::new().section(Section::new("aside", Document::new())),
        }
    }

    fn outcome(&self) -> Outcome {
        match self {
            Self::Refused { n: _ } => Outcome::Error,
            Self::Header { total: _ }
            | Self::Tick { n: _ }
            | Self::Broken { n: _ }
            | Self::Note { text: _ }
            | Self::Detail { n: _ }
            | Self::Plain { n: _ }
            | Self::Empty
            | Self::Pair { n: _ }
            | Self::Wide { n: _ }
            | Self::Aside
            | Self::Title
            | Self::Hollow
            | Self::Titled => Outcome::Success,
        }
    }

    fn exit_code(&self) -> u8 {
        match self {
            Self::Refused { n: _ } => 5,
            Self::Header { total: _ }
            | Self::Tick { n: _ }
            | Self::Broken { n: _ }
            | Self::Note { text: _ }
            | Self::Detail { n: _ }
            | Self::Plain { n: _ }
            | Self::Empty
            | Self::Pair { n: _ }
            | Self::Wide { n: _ }
            | Self::Aside
            | Self::Title
            | Self::Hollow
            | Self::Titled => 0,
        }
    }
}

#[derive(Parser)]
#[command(name = "toy", version, about = "toy", env_prefix = "TOY")]
struct Toy {
    #[command(flatten)]
    output: OutputArgs,
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Show one value.
    Status {
        /// Fail with its own exit code.
        #[arg(long)]
        failing: bool,
    },
    /// Show records.
    Events {
        /// How the records are produced: `fixed` (three), `lockstep` (each
        /// after a line on stdin), `endless`, `fail` (the third fails),
        /// `counted` (three, then a failure, counting each pull), `refused`
        /// (a record whose own outcome is an error), `broken` (a record that
        /// fails half way through its serialization), `alternate` (tables
        /// of two kinds, A, A, B, A), `between` (fields between two tables of
        /// one kind), `plain` (a table with no header row), `empty-header`
        /// (an empty header record), `pair` (a record of two tables of one
        /// header), `wide` (a row wider than its header), `empty`,
        /// `paragraph`, `heading`, `empty-heading`, or `section` (that
        /// record between two ticks), or `refuse` (the handler fails).
        #[arg(long, default_value = "fixed")]
        mode: String,
    },
}

/// The records `counted` pulled, so a run that hides its output can show it
/// still pulled them all.
static PULLS: AtomicUsize = AtomicUsize::new(0);

const THREE: NonZeroU8 = NonZeroU8::MIN.saturating_add(2);

fn third_fails() -> anyhow::Error {
    CommandError::new("the third record failed")
        .code("third")
        .exit_code(THREE)
        .into()
}

fn wait_for_line() {
    let mut line = String::new();
    let _ = io::stdin().lock().read_line(&mut line);
}

/// The records of one table, with `between` after the first of them.
fn aside(header: Event, between: Event) -> Records<'static> {
    Records::new(
        header,
        [Event::Tick { n: 1 }, between, Event::Tick { n: 2 }]
            .into_iter()
            .map(Ok),
    )
}

fn events(mode: &str) -> anyhow::Result<Records<'static>> {
    let header = Event::Header { total: 3 };
    Ok(match mode {
        "fixed" => Records::new(header, (1..=3).map(|n| Ok(Event::Tick { n }))),
        "lockstep" => Records::new(
            header,
            (1..=3).map(|n| {
                wait_for_line();
                Ok(Event::Tick { n })
            }),
        ),
        "endless" => Records::new(header, (1..).map(|n| Ok(Event::Tick { n }))),
        "fail" => Records::new(
            header,
            (1..=3).map(
                |n| {
                    if n == 3 { Err(third_fails()) } else { Ok(Event::Tick { n }) }
                },
            ),
        ),
        "counted" => Records::new(
            header,
            (1..=4).map(|n| {
                PULLS.fetch_add(1, Ordering::SeqCst);
                if n == 4 { Err(third_fails()) } else { Ok(Event::Tick { n }) }
            }),
        ),
        "refused" => Records::new(
            header,
            [Event::Refused { n: 1 }, Event::Tick { n: 2 }]
                .into_iter()
                .map(Ok),
        ),
        "alternate" => Records::new(
            header,
            [
                Event::Tick { n: 1 },
                Event::Note {
                    text: "first".to_owned(),
                },
                Event::Tick { n: 2 },
            ]
            .into_iter()
            .map(Ok),
        ),
        "between" => Records::new(
            header,
            [Event::Detail { n: 1 }, Event::Tick { n: 2 }]
                .into_iter()
                .map(Ok),
        ),
        "plain" => Records::new(
            header,
            [Event::Plain { n: 1 }, Event::Plain { n: 2 }]
                .into_iter()
                .map(Ok),
        ),
        "empty-header" => Records::new(
            Event::Empty,
            [Event::Tick { n: 1 }, Event::Tick { n: 2 }]
                .into_iter()
                .map(Ok),
        ),
        "pair" => Records::new(header, [Event::Pair { n: 1 }].into_iter().map(Ok)),
        "wide" => Records::new(header, [Event::Wide { n: 1 }].into_iter().map(Ok)),
        "empty" => aside(header, Event::Empty),
        "paragraph" => aside(header, Event::Aside),
        "heading" => aside(header, Event::Title),
        "empty-heading" => aside(header, Event::Hollow),
        "section" => aside(header, Event::Titled),
        "broken" => Records::new(
            header,
            [
                Event::Tick { n: 1 },
                Event::Broken { n: 2 },
                Event::Tick { n: 3 },
            ]
            .into_iter()
            .map(Ok),
        ),
        _ => return Err(anyhow!("the toy refuses {mode}")),
    })
}

fn handle(toy: Toy) -> anyhow::Result<Reply<'static>> {
    Ok(match toy.command {
        Cmd::Status { failing } => Reply::single(Status {
            pending: 2,
            failing,
        }),
        Cmd::Events { mode } => events(&mode)?.into(),
    })
}

fn app(formats: Formats) -> App<Toy> {
    App::<Toy>::new("toy")
        .formats(formats)
        .view(|toy| toy.output.view())
}

fn run_app(app: App<Toy>, args: &[&str]) -> ExitCode {
    app.run_from(iter::once("toy").chain(args.iter().copied()), handle)
}

fn run(args: &[&str]) -> ExitCode {
    run_app(app(Formats::builtin().add(&YAML)), args)
}

/// The lines of `text`, each parsed as one JSON value.
#[expect(clippy::panic, reason = "test helper panics on invalid JSON output")]
fn json_lines(text: &str) -> Vec<Value> {
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap_or_else(|error| panic!("{line}: {error}")))
        .collect()
}

fn has_string_tag(value: &Value) -> bool {
    matches!(value.get("type"), Some(Value::String(_)))
}

#[test]
fn whole_json_is_one_array_of_typed_records() {
    let Some(output) = child::in_child(CHILD, "whole_json_is_one_array_of_typed_records", &[])
    else {
        assert_eq!(
            child::case(|| run(&["events", "--json"])),
            ExitCode::SUCCESS
        );
        return;
    };
    let records: Vec<Value> = serde_json::from_str(&child::case_stdout(&output)).unwrap();
    assert_eq!(records.len(), 4);
    assert!(records.iter().all(has_string_tag));
}

/// The third record fails with exit code 3: what was pulled stays on stdout
/// and the envelope goes to stderr.
fn failed_envelope(output: &process::Output) {
    failed_stderr(&String::from_utf8_lossy(&output.stderr));
}

/// [`failed_envelope`] for the text of stderr.
#[expect(clippy::panic, reason = "test helper panics on non-JSON stderr")]
fn failed_stderr(stderr: &str) {
    let envelope: Value =
        serde_json::from_str(stderr).unwrap_or_else(|error| panic!("{stderr}: {error}"));
    let text = envelope.to_string();
    assert!(text.contains("the third record failed"), "{text}");
    assert!(text.contains(r#""third""#), "{text}");
}

#[test]
fn the_third_record_fails_and_the_collected_array_is_closed() {
    let test = "the_third_record_fails_and_the_collected_array_is_closed";
    let Some(output) = child::in_child(CHILD, test, &[]) else {
        assert_eq!(
            child::case(|| run(&["events", "--mode", "fail", "--json"])),
            ExitCode::from(3)
        );
        return;
    };
    let records: Vec<Value> = serde_json::from_str(&child::case_stdout(&output)).unwrap();
    assert_eq!(records.len(), 3);
    failed_envelope(&output);
}

#[test]
fn the_third_record_fails_and_the_streamed_lines_stay() {
    let test = "the_third_record_fails_and_the_streamed_lines_stay";
    let Some(output) = child::in_child(CHILD, test, &[]) else {
        assert_eq!(
            child::case(|| run(&["events", "--mode", "fail", "--stream", "--json"])),
            ExitCode::from(3)
        );
        return;
    };
    assert_eq!(json_lines(&child::case_stdout(&output)).len(), 3);
    failed_envelope(&output);
}

#[test]
fn a_parse_error_under_bare_stream_is_a_json_error() {
    let test = "a_parse_error_under_bare_stream_is_a_json_error";
    let Some(output) = child::in_child(CHILD, test, &[]) else {
        assert_eq!(
            child::case(|| run(&["events", "--stream", "--bogus"])),
            ExitCode::from(2)
        );
        return;
    };
    assert_eq!(child::case_stdout(&output), "");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let envelope: Value =
        serde_json::from_str(&stderr).unwrap_or_else(|error| panic!("{stderr}: {error}"));
    assert!(envelope.to_string().contains(r#""usage""#), "{stderr}");
}

#[test]
fn a_handler_error_under_bare_stream_is_a_json_error() {
    let test = "a_handler_error_under_bare_stream_is_a_json_error";
    let Some(output) = child::in_child(CHILD, test, &[]) else {
        assert_eq!(
            child::case(|| run(&["events", "--mode", "refuse", "--stream"])),
            ExitCode::FAILURE
        );
        return;
    };
    assert_eq!(child::case_stdout(&output), "");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let envelope: Value =
        serde_json::from_str(&stderr).unwrap_or_else(|error| panic!("{stderr}: {error}"));
    assert!(
        envelope.to_string().contains("the toy refuses refuse"),
        "{stderr}"
    );
}

/// The records of `mode`, for a test that shows them without `App`.
#[expect(clippy::panic, reason = "test fixture helper panics on invalid mode")]
fn records(mode: &str) -> Records<'static> {
    events(mode).unwrap_or_else(|error| panic!("{error}"))
}

/// The stdout of a child under `scope` that wrote the records of `test` as one
/// run.
fn written_in(
    scope: child::Scope,
    test: &str,
    args: &[&str],
    vars: &[(&str, &str)],
) -> Option<String> {
    let Some(output) = child::in_child(scope, test, vars) else {
        assert_eq!(
            child::case(|| run(args)),
            ExitCode::SUCCESS,
            "{test} child exited non-zero"
        );
        return None;
    };
    Some(child::case_stdout(&output))
}

/// The stdout of a child that wrote the records of `test` as one run.
fn written(test: &str, args: &[&str], vars: &[(&str, &str)]) -> Option<String> {
    written_in(CHILD, test, args, vars)
}

#[test]
fn a_record_that_fails_to_serialize_leaves_no_partial_line() {
    let test = "a_record_that_fails_to_serialize_leaves_no_partial_line";
    let Some(output) = child::in_child(CHILD, test, &[]) else {
        assert_eq!(
            child::case(|| run(&["events", "--mode", "broken", "--stream", "--json"])),
            ExitCode::FAILURE
        );
        return;
    };
    let stdout = child::case_stdout(&output);
    assert!(stdout.ends_with('\n'), "{stdout:?}");
    assert_eq!(json_lines(&stdout).len(), 2, "{stdout:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("the record does not serialize"), "{stderr}");
}

#[test]
fn a_collected_record_that_fails_to_serialize_writes_its_error_and_no_output() {
    let test = "a_collected_record_that_fails_to_serialize_writes_its_error_and_no_output";
    let Some(output) = child::in_child(CHILD, test, &[]) else {
        assert_eq!(
            child::case(|| run(&["events", "--mode", "broken", "--json"])),
            ExitCode::FAILURE
        );
        return;
    };
    assert_eq!(child::case_stdout(&output), "");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("the record does not serialize"), "{stderr}");
}

#[test]
fn a_parse_error_after_the_bad_argument_still_sees_stream() {
    let test = "a_parse_error_after_the_bad_argument_still_sees_stream";
    let Some(output) = child::in_child(CHILD, test, &[]) else {
        assert_eq!(
            child::case(|| run(&["events", "--bogus", "--stream"])),
            ExitCode::from(2)
        );
        return;
    };
    assert_eq!(child::case_stdout(&output), "");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let envelope: Value =
        serde_json::from_str(&stderr).unwrap_or_else(|error| panic!("{stderr}: {error}"));
    assert!(envelope.to_string().contains(r#""usage""#), "{stderr}");
}

#[test]
fn a_record_whose_outcome_is_an_error_is_collected_to_stdout_and_exits_zero() {
    let test = "a_record_whose_outcome_is_an_error_is_collected_to_stdout_and_exits_zero";
    let Some(stdout) = written(test, &["events", "--mode", "refused", "--json"], &[]) else {
        return;
    };
    let records: Vec<Value> = serde_json::from_str(&stdout).unwrap();
    assert_eq!(records.len(), 3, "{stdout}");
}

#[test]
fn a_record_whose_outcome_is_an_error_is_streamed_to_stdout_and_exits_zero() {
    let test = "a_record_whose_outcome_is_an_error_is_streamed_to_stdout_and_exits_zero";
    let Some(stdout) = written(
        test,
        &["events", "--mode", "refused", "--stream", "--json"],
        &[],
    ) else {
        return;
    };
    assert_eq!(json_lines(&stdout).len(), 3, "{stdout}");
}

#[test]
fn collected_records_of_one_table_each_are_one_table_in_tsv() {
    let test = "collected_records_of_one_table_each_are_one_table_in_tsv";
    if let Some(stdout) = written(test, &["events", "--format", "tsv"], &[]) {
        insta::assert_snapshot!("records_tsv", stdout);
    }
}

#[test]
fn collected_records_of_one_table_each_are_one_table_in_pretty() {
    let test = "collected_records_of_one_table_each_are_one_table_in_pretty";
    if let Some(stdout) = written(test, &["events", "--format", "pretty"], &[]) {
        insta::assert_snapshot!("records_pretty", stdout);
    }
}

#[test]
fn show_records_writes_the_records_without_app() {
    let test = "show_records_writes_the_records_without_app";
    let Some(output) = child::in_child(CHILD, test, &[]) else {
        let code =
            child::case(|| View::new(&JSON, ColorMode::Never).show_records(records("fixed")));
        assert!(matches!(code, Ok(code) if code == ExitCode::SUCCESS));
        return;
    };
    let written: Vec<Value> = serde_json::from_str(&child::case_stdout(&output)).unwrap();
    assert_eq!(written.len(), 4);
}

#[test]
fn show_records_returns_the_error_of_the_iterator_without_app() {
    let test = "show_records_returns_the_error_of_the_iterator_without_app";
    let Some(output) = child::in_child(CHILD, test, &[]) else {
        let result = child::case(|| {
            View::new(&JSON, ColorMode::Never)
                .stream(true)
                .show_records(records("fail"))
        });
        let Err(error) = result else {
            panic!("the iterator failed and the run did not");
        };
        let failure = error.downcast_ref::<CommandError>();
        assert_eq!(
            failure.map(ToString::to_string).as_deref(),
            Some("the third record failed")
        );
        return;
    };
    assert_eq!(json_lines(&child::case_stdout(&output)).len(), 3);
}

/// The formats whose stream form is written for `--stream`.
const BUILT_IN: [&str; 4] = ["tsv", "csv", "markdown", "pretty"];

/// One snapshot per built-in format of the records of `$mode` under
/// `--stream`. A CSV snapshot shows each carriage return as `<CR>`, since
/// insta normalizes line breaks.
macro_rules! stream_snapshots {
    ($($test:ident: $mode:literal;)*) => {$(
        #[test]
        fn $test() {
            for format in BUILT_IN {
                let args = &["events", "--mode", $mode, "--stream"];
                let Some(stdout) = written(stringify!($test), args, &[("TOY_FORMAT", format)])
                else {
                    return;
                };
                insta::assert_snapshot!(
                    format!("{}_{format}", stringify!($test)),
                    stdout.replace('\r', "<CR>")
                );
            }
        }
    )*};
}

stream_snapshots! {
    stream_of_records_of_one_table: "fixed";
    stream_of_records_of_two_tables_that_alternate: "alternate";
    stream_of_fields_between_two_tables_of_one_header: "between";
    stream_of_a_plain_table: "plain";
}
