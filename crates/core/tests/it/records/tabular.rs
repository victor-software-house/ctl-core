//! Streaming delivery, format selection, and tabular/pretty stream behavior.
use std::sync::atomic::Ordering;

use ctl_core::prelude::{ExitCode, FormatName, Formats, JsonLayout};

use super::{
    PULLS, app, failed_envelope, failed_stderr, has_string_type, json_lines, run, run_app,
    wait_for_line, written_in,
};
use crate::common::{child, live};

const CHILD: child::Scope = child::Scope::new("CTL_CORE_RECORDS_CHILD", "records::tabular");

/// The stdout of a child that wrote the records of `test` as one run.
fn written(test: &str, args: &[&str], vars: &[(&str, &str)]) -> Option<String> {
    written_in(CHILD, test, args, vars)
}

/// Answer each record the child writes with a line on its stdin, so the child
/// produces the next one only then, and return the lines read. A run that
/// collects its records before it writes the first never answers, and the
/// read ends at the deadline.
fn lockstep(test: &str, args: &[&str], vars: &[(&str, &str)]) -> Vec<String> {
    lockstep_lines(test, args, vars, [1, 1])
}

/// [`lockstep`] for a format that writes `first` lines for the header
/// record, then `each` lines for each record after it.
fn lockstep_lines(
    test: &str,
    args: &[&str],
    vars: &[(&str, &str)],
    [first, each]: [usize; 2],
) -> Vec<String> {
    let Some(mut live) = live::spawn(CHILD, test, vars) else {
        live::serve(ExitCode::SUCCESS, || run(args));
    };
    let mut lines: Vec<String> = (0..first).map(|_| live.read_line()).collect();
    for _ in 0..3 {
        live.write_line("go");
        lines.extend((0..each).map(|_| live.read_line()));
    }
    let ended = live.finish();
    assert!(ended.status.success(), "{}", ended.stderr);
    assert_eq!(
        ended.stderr, "",
        "expected empty stderr from lockstep child"
    );
    lines
}

#[test]
fn json_records_arrive_one_line_at_a_time() {
    let lines = lockstep(
        "json_records_arrive_one_line_at_a_time",
        &["events", "--mode", "lockstep", "--stream", "--json"],
        &[],
    );
    let records = json_lines(&lines.join("\n"));
    assert!(records.iter().all(has_string_type), "{lines:?}");
    assert_eq!(records.len(), 4);
}

#[test]
fn tsv_writes_its_header_and_first_row_then_one_line_per_record() {
    let lines = lockstep_lines(
        "tsv_writes_its_header_and_first_row_then_one_line_per_record",
        &[
            "events", "--mode", "lockstep", "--stream", "--format", "tsv",
        ],
        &[],
        [2, 1],
    );
    assert_eq!(
        lines,
        ["type\tn", "header\t3", "tick\t1", "tick\t2", "tick\t3"]
    );
}

#[test]
fn pretty_writes_each_record_before_the_next_is_produced() {
    let lines = lockstep_lines(
        "pretty_writes_each_record_before_the_next_is_produced",
        &[
            "events", "--mode", "lockstep", "--stream", "--format", "pretty",
        ],
        &[],
        [5, 6],
    );
    let blank = lines.iter().filter(|line| line.is_empty()).count();
    assert_eq!(blank, 3, "{lines:?}");
    assert_eq!(lines.len(), 23, "{lines:?}");
}

#[test]
fn a_format_with_no_stream_form_writes_each_record_as_it_arrives() {
    let lines = lockstep(
        "a_format_with_no_stream_form_writes_each_record_as_it_arrives",
        &[
            "events", "--mode", "lockstep", "--stream", "--format", "yaml",
        ],
        &[],
    );
    assert!(
        lines.iter().all(|line| line.starts_with("yaml:{\"type\":")),
        "{lines:?}"
    );
}

#[test]
fn an_endless_stream_ends_quietly_when_the_reader_closes_the_pipe() {
    let test = "an_endless_stream_ends_quietly_when_the_reader_closes_the_pipe";
    let Some(mut live) = live::spawn(CHILD, test, &[]) else {
        live::serve(ExitCode::SUCCESS, || {
            run(&["events", "--mode", "endless", "--stream", "--json"])
        });
    };
    let first = live.read_line();
    assert!(first.contains("\"header\""), "{first}");
    let ended = live.finish();
    assert!(ended.status.success(), "{}", ended.stderr);
    assert_eq!(ended.stderr, "");
}

#[test]
fn a_variable_streams_the_records() {
    let lines = lockstep(
        "a_variable_streams_the_records",
        &["events", "--mode", "lockstep", "--json"],
        &[("TOY_STREAM", "true")],
    );
    assert_eq!(lines.len(), 4);
}

#[test]
fn a_closed_stdout_does_not_hide_a_failed_iterator() {
    let test = "a_closed_stdout_does_not_hide_a_failed_iterator";
    let Some(mut live) = live::spawn(CHILD, test, &[]) else {
        live::serve(ExitCode::from(3), || {
            wait_for_line();
            run(&["events", "--mode", "fail", "--json"])
        });
    };
    live.close_stdout();
    live.write_line("go");
    let ended = live.finish();
    assert!(ended.status.success(), "{}", ended.stderr);
    failed_stderr(&ended.stderr);
}

/// A child cannot have a terminal, so this proves the stream default beats
/// the piped default, `tsv`; the terminal default is `pretty`, which the
/// stream default beats the same way.
#[test]
fn stream_alone_writes_json_lines_on_a_pipe() {
    let Some(output) = child::in_child(CHILD, "stream_alone_writes_json_lines_on_a_pipe", &[])
    else {
        assert_eq!(
            child::case(|| run(&["events", "--stream"])),
            ExitCode::SUCCESS
        );
        return;
    };
    let records = json_lines(&child::case_stdout(&output));
    assert_eq!(records.len(), 4);
    assert!(records.iter().all(has_string_type));
}

#[test]
fn a_single_value_streams_as_one_compact_line_with_no_type() {
    let test = "a_single_value_streams_as_one_compact_line_with_no_type";
    let Some(output) = child::in_child(CHILD, test, &[]) else {
        assert_eq!(
            child::case(|| run(&["status", "--stream", "--json"])),
            ExitCode::SUCCESS
        );
        return;
    };
    assert_eq!(child::case_stdout(&output), "{\"pending\":2}\n");
}

#[test]
fn a_failed_value_under_stream_goes_to_stderr_with_its_own_code() {
    let test = "a_failed_value_under_stream_goes_to_stderr_with_its_own_code";
    let Some(output) = child::in_child(CHILD, test, &[]) else {
        assert_eq!(
            child::case(|| run(&["status", "--failing", "--stream", "--json"])),
            ExitCode::from(4)
        );
        return;
    };
    assert_eq!(child::case_stdout(&output), "");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("\"pending\""), "{stderr}");
}

#[test]
fn a_pretty_layout_still_streams_one_record_per_line() {
    let test = "a_pretty_layout_still_streams_one_record_per_line";
    let Some(output) = child::in_child(CHILD, test, &[]) else {
        let app = app(Formats::builtin()).json_layout(JsonLayout::Pretty);
        assert_eq!(
            child::case(|| run_app(app, &["events", "--stream", "--json"])),
            ExitCode::SUCCESS
        );
        return;
    };
    assert_eq!(json_lines(&child::case_stdout(&output)).len(), 4);
}

#[test]
fn quiet_hides_the_stream_default_and_still_drains_the_records() {
    let test = "quiet_hides_the_stream_default_and_still_drains_the_records";
    let Some(output) = child::in_child(CHILD, test, &[]) else {
        let code = child::case(|| run(&["events", "--mode", "counted", "--stream", "--quiet"]));
        assert_eq!(code, ExitCode::from(3));
        assert_eq!(PULLS.load(Ordering::SeqCst), 4);
        return;
    };
    assert_eq!(child::case_stdout(&output), "");
    failed_envelope(&output);
}

#[test]
fn quiet_does_not_hide_a_named_machine_format_under_stream() {
    let test = "quiet_does_not_hide_a_named_machine_format_under_stream";
    let Some(output) = child::in_child(CHILD, test, &[]) else {
        assert_eq!(
            child::case(|| run(&["events", "--stream", "--json", "--quiet"])),
            ExitCode::SUCCESS
        );
        return;
    };
    assert_eq!(json_lines(&child::case_stdout(&output)).len(), 4);
}

#[test]
fn a_removed_stream_default_is_a_usage_error_that_lists_the_registered_names() {
    let test = "a_removed_stream_default_is_a_usage_error_that_lists_the_registered_names";
    let Some(output) = child::in_child(CHILD, test, &[]) else {
        let app = app(Formats::builtin().remove(FormatName::JSON));
        assert_eq!(
            child::case(|| run_app(app, &["events", "--stream"])),
            ExitCode::from(2)
        );
        return;
    };
    assert_eq!(child::case_stdout(&output), "");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let unwrapped = stderr.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        unwrapped.contains(
            "the stream default `json` is not registered; use one of pretty, tsv, csv, markdown"
        ),
        "{stderr}"
    );
}

/// `jsonl` is not a format: the stream form of `json` is one line per record.
/// This passed before records existed too, and stays as a guard against adding
/// the name.
#[test]
fn there_is_no_jsonl_format() {
    let Some(output) = child::in_child(CHILD, "there_is_no_jsonl_format", &[]) else {
        assert_eq!(
            child::case(|| run(&["status", "--format", "jsonl"])),
            ExitCode::from(2)
        );
        return;
    };
    assert_eq!(child::case_stdout(&output), "");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("unknown format `jsonl`"), "{stderr}");
}

#[test]
fn a_variable_names_the_format_under_stream() {
    let test = "a_variable_names_the_format_under_stream";
    let Some(stdout) = written(test, &["events", "--stream"], &[("TOY_FORMAT", "yaml")]) else {
        return;
    };
    assert_eq!(stdout.lines().count(), 4, "{stdout}");
    assert!(
        stdout
            .lines()
            .all(|line| line.starts_with("yaml:{\"type\":")),
        "{stdout}"
    );
}

#[test]
fn the_json_flag_beats_a_format_variable_under_stream() {
    let test = "the_json_flag_beats_a_format_variable_under_stream";
    let Some(stdout) = written(
        test,
        &["events", "--stream", "--json"],
        &[("TOY_FORMAT", "yaml")],
    ) else {
        return;
    };
    assert_eq!(json_lines(&stdout).len(), 4, "{stdout}");
}

#[test]
fn forced_colour_never_reaches_json_lines() {
    let test = "forced_colour_never_reaches_json_lines";
    let vars = [
        ("CLICOLOR_FORCE", "1"),
        ("FORCE_COLOR", "3"),
        ("COLORTERM", "truecolor"),
    ];
    let Some(stdout) = written(test, &["events", "--stream", "--json"], &vars) else {
        return;
    };
    assert!(!stdout.contains('\u{1b}'), "{stdout:?}");
    assert_eq!(json_lines(&stdout).len(), 4);
}

macro_rules! tabular_child_tests {
    ($helper:ident; $($name:ident => ($($arg:expr),* $(,)?);)*) => {$(
        #[test]
        fn $name() {
            $helper(stringify!($name), $($arg),*);
        }
    )*};
}

fn assert_streamed_table_matches_collected(test: &str, format: &str) {
    let Some(streamed) = written(
        test,
        &["events"],
        &[("TOY_STREAM", "true"), ("TOY_FORMAT", format)],
    ) else {
        return;
    };
    let Some(collected) = written(test, &["events"], &[("TOY_FORMAT", format)]) else {
        return;
    };
    assert_eq!(streamed, collected, "{format}");
}

tabular_child_tests! {
    assert_streamed_table_matches_collected;
    a_streamed_table_is_the_collected_table_in_tsv => ("tsv");
    a_streamed_table_is_the_collected_table_in_csv => ("csv");
    a_streamed_table_is_the_collected_table_in_markdown => ("markdown");
}

fn assert_forced_colour_never_reaches_tabular_stream(test: &str, format: &str) {
    let vars = [
        ("CLICOLOR_FORCE", "1"),
        ("FORCE_COLOR", "3"),
        ("COLORTERM", "truecolor"),
        ("TOY_FORMAT", format),
    ];
    let Some(stdout) = written(test, &["events", "--stream"], &vars) else {
        return;
    };
    assert!(!stdout.contains('\u{1b}'), "{format}: {stdout:?}");
    assert!(stdout.contains("tick"), "{format}: {stdout:?}");
}

tabular_child_tests! {
    assert_forced_colour_never_reaches_tabular_stream;
    forced_colour_never_reaches_a_tsv_stream => ("tsv");
    forced_colour_never_reaches_a_csv_stream => ("csv");
    forced_colour_never_reaches_a_markdown_stream => ("markdown");
}

#[test]
fn a_pretty_stream_writes_colour_when_asked() {
    let test = "a_pretty_stream_writes_colour_when_asked";
    let args = &[
        "events", "--stream", "--format", "pretty", "--color", "always",
    ];
    let Some(stdout) = written(test, args, &[]) else {
        return;
    };
    assert!(stdout.contains('\u{1b}'), "{stdout:?}");
}

#[test]
fn a_pretty_stream_writes_no_colour_when_refused() {
    let test = "a_pretty_stream_writes_no_colour_when_refused";
    let args = &[
        "events", "--stream", "--format", "pretty", "--color", "never",
    ];
    let vars = [("CLICOLOR_FORCE", "1"), ("FORCE_COLOR", "3")];
    let Some(stdout) = written(test, args, &vars) else {
        return;
    };
    assert!(!stdout.contains('\u{1b}'), "{stdout:?}");
}

/// The stdout of the records of `mode` under `--stream` in `format`.
fn streamed(test: &str, mode: &str, format: &str) -> Option<String> {
    written(
        test,
        &["events", "--mode", mode, "--stream"],
        &[("TOY_FORMAT", format)],
    )
}

#[derive(Copy, Clone)]
enum StreamMode {
    Streamed,
    Collected,
}

impl StreamMode {
    const fn env_value(self) -> &'static str {
        match self {
            Self::Streamed => "true",
            Self::Collected => "false",
        }
    }
}

/// The stdout of `toy status` in `format`, streamed or collected.
fn status(test: &str, format: &str, mode: StreamMode) -> Option<String> {
    written(
        test,
        &["status"],
        &[("TOY_FORMAT", format), ("TOY_STREAM", mode.env_value())],
    )
}

fn assert_two_tables_same_bytes_streamed(test: &str, format: &str, expected: &str) {
    let Some(streamed) = status(test, format, StreamMode::Streamed) else {
        return;
    };
    let Some(collected) = status(test, format, StreamMode::Collected) else {
        return;
    };
    assert_eq!(collected, expected, "{format}");
    assert_eq!(streamed, expected, "{format}");
}

tabular_child_tests! {
    assert_two_tables_same_bytes_streamed;
    // ast-grep-ignore: no-escaped-newline -- TODO(CTC-075)
    a_value_of_two_tables_of_one_header_writes_the_same_bytes_streamed_in_tsv => ("tsv", "k\tv\na\t1\n\nk\tv\nb\t2\n");
    a_value_of_two_tables_of_one_header_writes_the_same_bytes_streamed_in_csv => ("csv", "k,v\r\na,1\r\n\r\nk,v\r\nb,2\r\n");
    // ast-grep-ignore: no-escaped-newline -- TODO(CTC-075)
    a_value_of_two_tables_of_one_header_writes_the_same_bytes_streamed_in_markdown => ("markdown", "# one\n\n| k | v |\n| --- | --- |\n| a | 1 |\n\n# two\n\n| k | v |\n| --- | --- |\n| b | 2 |\n");
}

fn assert_adjacent_tables_not_merged(test: &str, format: &str, expected: &str) {
    let Some(stdout) = streamed(test, "pair", format) else {
        return;
    };
    assert_eq!(stdout, expected, "{format}");
}

tabular_child_tests! {
    assert_adjacent_tables_not_merged;
    // ast-grep-ignore: no-escaped-newline -- TODO(CTC-075)
    two_adjacent_tables_of_one_header_in_a_record_are_not_merged_in_tsv => ("tsv", "type\tn\nheader\t3\nfirst\t1\n\ntype\tn\nsecond\t1\n");
    two_adjacent_tables_of_one_header_in_a_record_are_not_merged_in_csv => ("csv", "type,n\r\nheader,3\r\nfirst,1\r\n\r\ntype,n\r\nsecond,1\r\n");
    // ast-grep-ignore: no-escaped-newline -- TODO(CTC-075)
    two_adjacent_tables_of_one_header_in_a_record_are_not_merged_in_markdown => ("markdown", "| type | n |\n| --- | --- |\n| header | 3 |\n| first | 1 |\n\n| type | n |\n| --- | --- |\n| second | 1 |\n");
}

fn assert_wider_row_starts_new_table(test: &str, format: &str, exact: Option<&str>) {
    let vars = |stream: &'static str| [("TOY_FORMAT", format), ("TOY_STREAM", stream)];
    let Some(streamed) = written(test, &["events", "--mode", "wide"], &vars("true")) else {
        return;
    };
    let Some(collected) = written(test, &["events", "--mode", "wide"], &vars("false")) else {
        return;
    };
    assert_eq!(streamed, collected, "{format}");
    if let Some(expected) = exact {
        assert_eq!(streamed, expected, "{format}");
    }
}

tabular_child_tests! {
    assert_wider_row_starts_new_table;
    // ast-grep-ignore: no-escaped-newline -- TODO(CTC-075)
    a_row_wider_than_the_header_starts_a_new_table_in_tsv => ("tsv", Some("type\tn\nheader\t3\n\ntype\tn\t\nwide\t1\textra\n"));
    a_row_wider_than_the_header_starts_a_new_table_in_csv => ("csv", None);
    a_row_wider_than_the_header_starts_a_new_table_in_markdown => ("markdown", None);
}

#[test]
fn a_block_the_dialect_leaves_out_does_not_end_a_csv_table() {
    let test = "a_block_the_dialect_leaves_out_does_not_end_a_csv_table";
    let Some(stdout) = streamed(test, "paragraph", "csv") else {
        return;
    };
    assert_eq!(stdout, "type,n\r\nheader,3\r\ntick,1\r\ntick,2\r\n");
}

#[test]
fn a_block_the_dialect_leaves_out_does_not_end_a_tsv_table() {
    let test = "a_block_the_dialect_leaves_out_does_not_end_a_tsv_table";
    let Some(stdout) = streamed(test, "heading", "tsv") else {
        return;
    };
    // ast-grep-ignore: no-escaped-newline -- TODO(CTC-075)
    assert_eq!(stdout, "type\tn\nheader\t3\ntick\t1\ntick\t2\n");
}

#[test]
fn an_empty_heading_does_not_end_a_markdown_table() {
    let test = "an_empty_heading_does_not_end_a_markdown_table";
    let Some(stdout) = streamed(test, "empty-heading", "markdown") else {
        return;
    };
    assert_eq!(
        stdout,
        // ast-grep-ignore: no-escaped-newline -- TODO(CTC-075)
        "| type | n |\n| --- | --- |\n| header | 3 |\n| tick | 1 |\n| tick | 2 |\n"
    );
}

// ast-grep-ignore: no-escaped-newline -- TODO(CTC-075)
const MARKDOWN_AFTER_HEADING: &str = "| type | n |\n| --- | --- |\n| header | 3 |\n| tick | 1 |\n\n# aside\n\n| type | n |\n| --- | --- |\n| tick | 2 |\n";

#[test]
fn a_markdown_heading_ends_the_table() {
    let test = "a_markdown_heading_ends_the_table";
    let Some(stdout) = streamed(test, "heading", "markdown") else {
        return;
    };
    assert_eq!(stdout, MARKDOWN_AFTER_HEADING);
}

#[test]
fn a_markdown_section_title_ends_the_table() {
    let test = "a_markdown_section_title_ends_the_table";
    let Some(stdout) = streamed(test, "section", "markdown") else {
        return;
    };
    assert_eq!(stdout, MARKDOWN_AFTER_HEADING);
}

fn assert_empty_record_changes_nothing(test: &str, format: &str, expected: &str) {
    let Some(stdout) = streamed(test, "empty", format) else {
        return;
    };
    assert_eq!(stdout, expected, "{format}");
}

tabular_child_tests! {
    assert_empty_record_changes_nothing;
    // ast-grep-ignore: no-escaped-newline -- TODO(CTC-075)
    an_empty_record_changes_nothing_in_a_tsv_stream => ("tsv", "type\tn\nheader\t3\ntick\t1\ntick\t2\n");
    an_empty_record_changes_nothing_in_a_csv_stream => ("csv", "type,n\r\nheader,3\r\ntick,1\r\ntick,2\r\n");
    // ast-grep-ignore: no-escaped-newline -- TODO(CTC-075)
    an_empty_record_changes_nothing_in_a_markdown_stream => ("markdown", "| type | n |\n| --- | --- |\n| header | 3 |\n| tick | 1 |\n| tick | 2 |\n");
}

/// What `pretty` writes for each record of the toy's table.
const PRETTY_HEADER: &str =
    // ast-grep-ignore: no-escaped-newline -- TODO(CTC-075)
    "┌────────┬───┐\n│ type   ┆ n │\n╞════════╪═══╡\n│ header ┆ 3 │\n└────────┴───┘\n";
const PRETTY_TICK_ONE: &str =
    // ast-grep-ignore: no-escaped-newline -- TODO(CTC-075)
    "┌──────┬───┐\n│ type ┆ n │\n╞══════╪═══╡\n│ tick ┆ 1 │\n└──────┴───┘\n";
const PRETTY_TICK_TWO: &str =
    // ast-grep-ignore: no-escaped-newline -- TODO(CTC-075)
    "┌──────┬───┐\n│ type ┆ n │\n╞══════╪═══╡\n│ tick ┆ 2 │\n└──────┴───┘\n";

#[test]
fn pretty_writes_no_blank_line_for_an_empty_header_record() {
    let test = "pretty_writes_no_blank_line_for_an_empty_header_record";
    let Some(stdout) = streamed(test, "empty-header", "pretty") else {
        return;
    };
    // ast-grep-ignore: no-escaped-newline -- TODO(CTC-075)
    assert_eq!(stdout, format!("{PRETTY_TICK_ONE}\n{PRETTY_TICK_TWO}"));
}

#[test]
fn pretty_writes_one_blank_line_for_an_empty_record_between_two_ticks() {
    let test = "pretty_writes_one_blank_line_for_an_empty_record_between_two_ticks";
    let Some(stdout) = streamed(test, "empty", "pretty") else {
        return;
    };
    assert_eq!(
        stdout,
        // ast-grep-ignore: no-escaped-newline -- TODO(CTC-075)
        format!("{PRETTY_HEADER}\n{PRETTY_TICK_ONE}\n{PRETTY_TICK_TWO}")
    );
}
