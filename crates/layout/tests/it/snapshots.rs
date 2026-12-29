//! Reviewed snapshots of every widget at widths 20, 40, 80, and 120. Each
//! snapshot is the plain text of the rendered lines, one file per width, in
//! `tests/snapshots`.

use ctl_layout::{Column, Frame, Indent, RecordStyle, RowSeparation, Rule, Stack, Table};
use ctl_text::{BoxChars, Context, Renderable, Text};
use insta::Settings;
use rstest::rstest;

use crate::common::{flags, ledger, paths, queue, releases};

const WIDTHS: [u16; 4] = [20, 40, 80, 120];

fn check(name: &str, widget: &dyn Renderable, box_chars: BoxChars) {
    for width in WIDTHS {
        let context = Context::new(width).using_box_chars(box_chars);
        let lines: Vec<String> = widget
            .render(&context)
            .iter()
            .map(ToString::to_string)
            .collect();
        let rendered = format!("{}\n", lines.join("\n"));
        let mut settings = Settings::clone_current();
        settings.set_snapshot_path("../snapshots");
        settings.set_prepend_module_to_snapshot(false);
        settings.set_omit_expression(true);
        settings.bind(|| insta::assert_snapshot!(format!("{name}_{width}"), rendered));
    }
}

fn unicode(name: &str, widget: &dyn Renderable) {
    check(name, widget, BoxChars::Unicode);
}

#[test]
fn grid() {
    unicode("grid", &queue(Frame::Grid, RowSeparation::None));
}

#[test]
fn grid_with_row_rules() {
    unicode("grid_row_rule", &queue(Frame::Grid, RowSeparation::Rule));
}

#[test]
fn grid_with_blank_rows() {
    unicode("grid_blank_rows", &queue(Frame::Grid, RowSeparation::Blank));
}

#[test]
fn ascii_grid() {
    check(
        "ascii_grid",
        &queue(Frame::Grid, RowSeparation::Rule),
        BoxChars::Ascii,
    );
}

#[test]
fn header_rule() {
    unicode(
        "header_rule",
        &queue(Frame::HeaderRule, RowSeparation::None),
    );
}

#[test]
fn header_rule_with_row_rules() {
    unicode(
        "header_rule_row_rule",
        &queue(Frame::HeaderRule, RowSeparation::Rule),
    );
}

#[test]
fn plain() {
    unicode("plain", &queue(Frame::Plain, RowSeparation::None));
}

#[test]
fn plain_with_row_rules() {
    unicode("plain_row_rule", &queue(Frame::Plain, RowSeparation::Rule));
}

#[test]
fn plain_with_blank_rows() {
    unicode(
        "plain_blank_rows",
        &queue(Frame::Plain, RowSeparation::Blank),
    );
}

#[test]
fn ellipsis_column_beside_a_path() {
    unicode("ellipsis_path", &paths());
}

#[test]
fn a_url_in_a_grid() {
    unicode("grid_url", &releases());
}

#[test]
fn a_url_in_a_plain_list() {
    unicode("plain_url", &releases().frame(Frame::Plain));
}

#[test]
fn stacked_flags() {
    unicode("stacked_flags", &flags());
}

#[test]
fn record_with_right_keys() {
    unicode("record_keys_right", &ledger());
}

#[test]
fn record_with_left_keys() {
    unicode("record_keys_left", &ledger().style(RecordStyle::KeysLeft));
}

#[test]
fn boxed_record() {
    unicode("record_boxed", &ledger().style(RecordStyle::Boxed));
}

#[test]
fn rule() {
    unicode("rule", &Rule::new());
}

#[test]
fn titled_rule() {
    unicode(
        "rule_titled",
        &Rule::titled(Text::plain("Let a ledger declare row separation")),
    );
}

#[test]
fn stack_of_a_rule_a_record_and_a_table() {
    let stack = Stack::new()
        .spacing(1)
        .push(Rule::titled(Text::plain("Ledger")))
        .push(ledger())
        .push(queue(Frame::HeaderRule, RowSeparation::None));
    unicode("stack", &stack);
}

#[test]
fn indented_table() {
    unicode(
        "indent",
        &Indent::new(4, queue(Frame::Plain, RowSeparation::None)),
    );
}

#[test]
fn help_choices_table() {
    let table = Table::new([
        Column::untitled(),
        Column::untitled(),
        Column::untitled(),
        Column::untitled(),
    ])
    .column_floor(0)
    .row([
        "-f",
        "--format",
        "[json|terminal|markdown|github|ai|sarif]",
        "Output representation [env: APP_FORMAT]",
    ])
    .row([
        "-c",
        "--color",
        "[auto|always|never]",
        "Pretty-output colour policy. JSON never contains ANSI [default: auto] [env: APP_COLOR]",
    ])
    .row([
        "",
        "--no-color",
        "",
        "Force colourless pretty output. Wins over `--color`",
    ])
    .row([
        "-q",
        "--quiet",
        "",
        "Suppress successful pretty output [env: APP_QUIET]",
    ])
    .row([
        "",
        "--stream",
        "",
        "Write each record when the command produces it [env: APP_STREAM]",
    ])
    .row([
        "",
        "--json",
        "",
        "Shorthand for `--format json` [env: APP_JSON]",
    ]);

    assert_table_snapshot("help_choices_80", &table, 80);
}

fn assert_table_snapshot(name: &str, widget: &dyn Renderable, width: u16) {
    let context = Context::new(width).using_box_chars(BoxChars::Unicode);
    let lines: Vec<String> = widget
        .render(&context)
        .iter()
        .map(ToString::to_string)
        .collect();
    let rendered = format!("{}\n", lines.join("\n"));
    let mut settings = Settings::clone_current();
    settings.set_snapshot_path("../snapshots");
    settings.set_prepend_module_to_snapshot(false);
    settings.set_omit_expression(true);
    settings.bind(|| insta::assert_snapshot!(name, rendered));
}

fn audit_matrix_table() -> Table {
    const PACKAGES: [(&str, &str, &str, &str, &str, &str); 8] = [
        (
            "acme-core",
            "0.9.0-rc.30",
            "[json|terminal|markdown|github|ai|sarif]",
            "--allow-workflow-change",
            "published",
            "Compact width balancing minimizes mid-word folds and wrapped height across columns.",
        ),
        (
            "acme-layout",
            "0.9.0-rc.30",
            "[compact|widest-first|proportional]",
            "--column-floor",
            "verified",
            "Event-heap curves and branch-and-bound pruning keep wide tables single-digit ms.",
        ),
        (
            "acme-text",
            "0.9.0-rc.30",
            "[keep-words|fold|ellipsis]",
            "--max-cell-lines",
            "verified",
            "日本語テスト and emoji ✔ stay exact under UAX #14 breaks and double-width folds.",
        ),
        (
            "acme-release",
            "0.10.0-rc.24",
            "[patch|minor|major|patch!]",
            "--allow-static-registry-token",
            "released",
            "Publishes workspace crates through OIDC trusted publishing and https://example.test/releases/v0.10.0-rc.24.",
        ),
        (
            "acme-lint",
            "0.3.0-rc.12",
            "[error|warning|info|hint]",
            "--format",
            "passing",
            "Checks repository layout, prose rules, and syntax patterns in pre-commit.",
        ),
        (
            "acme-prose",
            "0.4.0-rc.9",
            "[auto|always|never]",
            "--color",
            "passing",
            "Enforces concise, active, scannable prose across markdown docs and PR bodies.",
        ),
        (
            "acme-sync",
            "0.2.0-rc.15",
            "[mirror|rebase|cherry-pick]",
            "--dry-run",
            "queued",
            "Tracks upstream commits and preserves clean patch queues without force pushes.",
        ),
        (
            "acme-runner",
            "0.5.0-rc.18",
            "[2x4|4x8|8x16|16x32]",
            "--ephemeral",
            "running",
            "Schedules ephemeral Linux microVMs on a build host within the shared vCPU budget.",
        ),
    ];

    let mut table = Table::new([
        Column::new("id"),
        Column::new("crate"),
        Column::new("version"),
        Column::new("choices"),
        Column::new("flag"),
        Column::new("state"),
        Column::new("notes"),
    ]);
    for idx in 0..24_usize {
        let (pkg, ver, choices, flag, state, notes) = PACKAGES[idx % PACKAGES.len()];
        table = table.row([
            format!("JOB-{:03}", idx + 1),
            pkg.to_owned(),
            ver.to_owned(),
            choices.to_owned(),
            flag.to_owned(),
            state.to_owned(),
            notes.to_owned(),
        ]);
    }
    table
}

#[rstest]
#[case::w80(80)]
#[case::w120(120)]
#[case::w160(160)]
fn large_audit_matrix_table(#[case] width: u16) {
    assert_table_snapshot(
        &format!("audit_matrix_{width}"),
        &audit_matrix_table(),
        width,
    );
}

#[test]
fn wide_ten_column_catalog_table() {
    let mut table = Table::new([
        Column::new("id"),
        Column::new("service"),
        Column::new("env"),
        Column::new("region"),
        Column::new("formats"),
        Column::new("cpu"),
        Column::new("mem"),
        Column::new("state"),
        Column::new("endpoint"),
        Column::new("summary"),
    ]);
    for idx in 0..20_usize {
        let env = match idx % 3 {
            0 => "prod",
            1 => "staging",
            _ => "canary",
        };
        let region = if idx % 2 == 0 { "us-east-1" } else { "eu-west-1" };
        let state = match idx % 4 {
            0 => "healthy",
            1 => "draining",
            2 => "deploying",
            _ => "degraded",
        };
        table = table.row([
            format!("SVC-{:02}", idx + 1),
            format!("worker-pool-{:02}", idx % 6 + 1),
            env.to_owned(),
            region.to_owned(),
            "[json|terminal|markdown]".to_owned(),
            format!("{}v", (idx % 4 + 1) * 2),
            format!("{}G", (idx % 4 + 1) * 4),
            state.to_owned(),
            format!("https://svc-{idx:02}.example.test/healthz"),
            format!(
                "Handles batch shard #{idx} with bounded retry backoff and zero-downtime rollover."
            ),
        ]);
    }
    assert_table_snapshot("wide_catalog_120", &table, 120);
}
