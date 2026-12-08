//! Conflicts, refused keys and values, and structured error envelopes for
//! `--input`.
use ctl_core::{formatdoc, indoc};

use super::{Case, FAIL, TASK, case, flat, has, run_in};
use crate::common::child;

const CHILD: child::Scope =
    child::Scope::new("CTL_CORE_INPUT_DOCUMENT_CHILD", "input_document::refusals");

/// Run a case, bind what the child wrote to `$out`, and in the child, which has
/// run it, leave the test, or the loop with `continue`.
macro_rules! ran {
    ($out:ident = $case:expr) => {
        let Some($out) = run_in(CHILD, &|| {}, &$case) else {
            return;
        };
    };
    ($out:ident = $case:expr,continue) => {
        let Some($out) = run_in(CHILD, &|| {}, &$case) else {
            continue;
        };
    };
}

const TASK_WITH_PR: &str = indoc! {"
    title: x
    priority: 2
    label: a
    pr: true
"};

#[track_caller]
fn lacks(haystack: &str, needle: &str) {
    let flat = flat(haystack);
    assert!(
        !flat.contains(needle),
        "{}",
        formatdoc! {"
            found {needle:?} in:
            {haystack}"}
    );
}

/// How many problems the error view wrote for the file `name`.
fn problems(stderr: &str, name: &str) -> usize {
    flat(stderr).matches(&format!("{name}:")).count()
}

#[test]
fn stdin_needs_a_format() {
    ran!(out = case(&[], &["add", "--input", "-"]).stdin(TASK).code(2));
    has(&out.stderr, "--input-format");
    assert_eq!(problems(&out.stderr, "<stdin>"), 1, "{}", out.stderr);
}

#[test]
fn dropped_by_default() {
    ran!(
        out = case(
            &[("task.yaml", TASK_WITH_PR)],
            &["add", "--input", "@task.yaml", "--no-pr"],
        )
    );
    has(&out.stdout, "pr: false, no_pr: true");
    lacks(&out.stderr, "task.yaml");
}

#[test]
fn refused_when_the_cli_asks() {
    ran!(
        out = case(
            &[("task.yaml", TASK_WITH_PR)],
            &["add", "--input", "@task.yaml", "--no-pr"],
        )
        .vars(&[(FAIL, "1")])
        .code(2)
    );
    has(&out.stderr, "task.yaml:4:1: pr:");
    has(&out.stderr, "--no-pr");
    assert_eq!(problems(&out.stderr, "task.yaml"), 1, "{}", out.stderr);
}

#[test]
fn a_key_loses_to_a_kept_partner_variable() {
    let case = Case {
        files: &[("task.yaml", "pr: true\n")],
        vars: &[("DOCTOY_NO_PR", "true")],
        args: &["add", "--input", "@task.yaml"],
        ..Case::default()
    };
    ran!(out = case);
    has(&out.stdout, "pr: false, no_pr: true");
}

#[test]
fn a_key_that_loses_to_a_kept_variable_is_refused_when_the_cli_asks() {
    ran!(
        out = case(
            &[("task.yaml", "pr: true\n")],
            &["add", "--input", "@task.yaml"],
        )
        .vars(&[("DOCTOY_NO_PR", "true"), (FAIL, "1")])
        .code(2)
    );
    has(&out.stderr, "task.yaml:1:1: pr:");
    has(&out.stderr, "DOCTOY_NO_PR");
}

#[test]
fn a_key_loses_to_an_argument_it_conflicts_with() {
    ran!(
        out = case(
            &[("task.yaml", "after: a\n")],
            &["add", "--input", "@task.yaml", "--before", "b"],
        )
    );
    has(&out.stdout, "after: None");
    has(&out.stdout, r#"before: Some("b")"#);
}

#[test]
fn two_keys_of_the_document_that_conflict_are_placed_on_the_key() {
    ran!(
        out = case(
            &[(
                "task.yaml",
                indoc! {"
                    before: b
                    after: a
                "},
            )],
            &["add", "--input", "@task.yaml"],
        )
        .code(2)
    );
    has(&out.stderr, "task.yaml:1:1: before:");
    has(&out.stderr, "cannot be used with '--after <AFTER>'");
}

#[test]
fn both_give_positionals() {
    ran!(
        out = case(
            &[("show.yaml", "id: QCTL-012\n")],
            &["show", "QCTL-007", "--input", "@show.yaml"],
        )
        .code(2)
    );
    has(&out.stderr, "show.yaml:1:1: id:");
    assert_eq!(problems(&out.stderr, "show.yaml"), 1, "{}", out.stderr);
}

#[test]
fn a_positional_after_a_gap_is_refused() {
    ran!(
        out = case(
            &[("copy.yaml", "to: b\n")],
            &["copy", "--input", "@copy.yaml"],
        )
        .code(2)
    );
    has(&out.stderr, "copy.yaml:1:1: to:");
}

#[test]
fn a_double_dash_on_the_command_line_refuses_a_positional_key() {
    ran!(
        out = case(
            &[("rows.yaml", "rows: [a]\n")],
            &["rows", "--input", "@rows.yaml", "--"],
        )
        .code(2)
    );
    has(&out.stderr, "rows.yaml:1:1: rows:");
    has(&out.stderr, "--");
}

#[test]
fn an_unknown_key() {
    ran!(
        out = case(
            &[(
                "task.yaml",
                indoc! {"
                    title: x
                    due: friday
                "},
            )],
            &["add", "--input", "@task.yaml"],
        )
        .code(2)
    );
    has(&out.stderr, "task.yaml:2:1: due: unknown key `due`");
}

#[test]
fn two_unknown_keys_are_reported_together() {
    ran!(
        out = case(
            &[(
                "task.yaml",
                indoc! {"
                    due: friday
                    title: x
                    owner: me
                "},
            )],
            &["add", "--input", "@task.yaml"],
        )
        .code(2)
    );
    has(&out.stderr, "task.yaml:1:1: due:");
    has(&out.stderr, "task.yaml:3:1: owner:");
}

#[test]
fn a_value_clap_refuses() {
    ran!(
        out = case(
            &[(
                "task.yaml",
                indoc! {"
                    title: x
                    label: a
                    priority: high
                "},
            )],
            &["add", "--input", "@task.yaml"],
        )
        .code(2)
    );
    has(&out.stderr, "task.yaml:3:11: priority:");
    has(&out.stderr, "invalid digit");
}

#[test]
fn a_value_under_num_args_is_placed_on_its_key() {
    ran!(
        out = case(
            &[(
                "task.yaml",
                indoc! {"
                    title: x
                    pair: a
                "},
            )],
            &["add", "--input", "@task.yaml"],
        )
        .code(2)
    );
    has(&out.stderr, "task.yaml:2:1: pair:");
}

#[test]
fn an_error_that_names_a_command_line_argument_is_clap_s_own() {
    ran!(
        out = case(
            &[("task.yaml", TASK)],
            &["add", "--input", "@task.yaml", "--priority", "high"],
        )
        .code(2)
    );
    has(&out.stderr, "invalid value 'high'");
    lacks(&out.stderr, "task.yaml");
}

#[test]
fn a_document_that_cannot_be_read_is_a_usage_error() {
    ran!(out = case(&[], &["add", "--input", "@missing.yaml"]).code(2));
    has(&out.stderr, "missing.yaml");
}

#[test]
fn an_extension_no_format_reads_is_a_usage_error() {
    ran!(out = case(&[("task.txt", TASK)], &["add", "--input", "@task.txt"]).code(2));
    has(&out.stderr, "unsupported extension .txt");
}

#[test]
fn an_input_format_no_format_has_is_refused() {
    ran!(
        out = case(
            &[("task.txt", TASK)],
            &["add", "--input", "@task.txt", "--input-format", "ini"],
        )
        .code(2)
    );
    has(&out.stderr, "invalid value 'ini'");
}

#[test]
fn a_root_that_is_not_a_mapping_is_refused() {
    ran!(
        out = case(
            &[(
                "task.yaml",
                indoc! {"
                    - a
                    - b
                "},
            )],
            &["add", "--input", "@task.yaml"],
        )
        .code(2)
    );
    has(&out.stderr, "must be a mapping");
}

#[test]
fn a_global_key_loses_to_the_same_flag_before_the_subcommand() {
    ran!(
        out = case(
            &[("task.yaml", "quiet: true\n")],
            &["--quiet", "add", "--input", "@task.yaml"]
        )
        .vars(&[(FAIL, "1")])
        .code(2)
    );
    has(&out.stderr, "task.yaml:1:1: quiet:");
    has(&out.stderr, "--quiet");
}

#[test]
fn a_count_of_256_is_refused_on_its_key() {
    ran!(
        out = case(
            &[(
                "task.yaml",
                indoc! {"
                    title: x
                    verbose: 256
                "},
            )],
            &["add", "--input", "@task.yaml"],
        )
        .code(2)
    );
    has(&out.stderr, "task.yaml:2:1: verbose:");
}

#[test]
fn a_value_no_argument_can_take_is_refused_on_its_line() {
    for (body, line) in [
        ("title: [a, b]\n", "task.yaml:1:8: title:"),
        ("title: {a: 1}\n", "task.yaml:1:8: title:"),
        ("pair: [a, b]\n", "task.yaml:1:7: pair:"),
        ("pr: maybe\n", "task.yaml:1:5: pr:"),
        ("label: [a, ~]\n", "task.yaml:1:12: label[1]:"),
        ("tag: [\"a,b\", c]\n", "task.yaml:1:7: tag[0]:"),
    ] {
        ran!(
            out = case(&[("task.yaml", body)], &["add", "--input", "@task.yaml"])
                .label(line)
                .code(2),
            continue
        );
        has(&out.stderr, line);
    }
}

#[test]
fn the_output_flags_are_no_keys() {
    for key in [
        "json",
        "format",
        "stream",
        "color",
        "no-color",
        "tsv",
        "input",
        "input-format",
    ] {
        let body = format!("{key}: x\n");
        ran!(
            out = case(&[("task.yaml", &body)], &["add", "--input", "@task.yaml"])
                .label(key)
                .code(2),
            continue
        );
        has(&out.stderr, &format!("task.yaml:1:1: {key}: unknown key"));
    }
}

#[test]
fn a_parse_error_under_json_carries_no_escape_byte() {
    ran!(
        out = case(
            &[("task.yaml", "priority: high\n")],
            &["add", "--input", "@task.yaml", "--format", "json"],
        )
        .vars(&[("CLICOLOR_FORCE", "1")])
        .code(2)
    );
    lacks(&out.stderr, "\u{1b}");
    let error: serde_json::Value = serde_json::from_str(out.stderr.trim()).unwrap();
    let error = &error["error"];
    assert_eq!(error["kind"], "usage", "{error}");
    assert!(
        error["message"]
            .as_str()
            .is_some_and(|message| message.ends_with("task.yaml has 1 problem")),
        "{error}"
    );
    let problems = error["problems"].as_array().unwrap();
    assert_eq!(problems.len(), 1, "{error}");
    assert_eq!(problems[0]["line"], 1, "{error}");
    assert_eq!(problems[0]["column"], 11, "{error}");
    assert_eq!(problems[0]["field"], "priority", "{error}");
    assert_eq!(error["parse"]["reason"], "value_validation", "{error}");
    assert_eq!(error["parse"]["value"], "high", "{error}");
    assert!(error["usage"].is_string(), "{error}");
}

#[test]
fn a_refused_document_under_json_has_a_problem_for_each_fault() {
    ran!(
        out = case(
            &[(
                "task.yaml",
                indoc! {"
                    due: friday
                    size: big
                "},
            )],
            &["add", "--input", "@task.yaml", "--format", "json"],
        )
        .code(2)
    );
    let error: serde_json::Value = serde_json::from_str(out.stderr.trim()).unwrap();
    let error = &error["error"];
    assert_eq!(error["kind"], "usage", "{error}");
    assert!(
        error["message"]
            .as_str()
            .is_some_and(|message| message.ends_with("task.yaml has 2 problems")),
        "{error}"
    );
    let problems = error["problems"].as_array().unwrap();
    assert_eq!(problems.len(), 2, "{error}");
    assert_eq!(problems[0]["line"], 1, "{error}");
    assert_eq!(problems[1]["line"], 2, "{error}");
    assert!(error.get("parse").is_none(), "{error}");
}
