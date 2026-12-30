//! The built-in tabular formats, `tsv`, `csv`, and `markdown`: what each writes
//! for each block, how a hostile value is escaped, and that `tsv` is the
//! default when stdout is a pipe.
//!
//! The output of each format on each case is a reviewed snapshot in
//! `tests/snapshots`. A CSV snapshot shows each carriage return as `<CR>`,
//! since insta normalizes line breaks. Edition 2024 makes `set_var` unsafe, so
//! each case that reads the process streams reruns this test binary as a child.
use std::iter;

use anyhow::anyhow;
use clap::{Parser, Subcommand};
use ctl_core::{
    format::{CSV, MARKDOWN, MARKDOWN_ALIGNED, TSV},
    prelude::*,
    unsafe_chars::is_unsafe,
};
use serde::Serialize;

use crate::common::child::{self, Scope};

/// A result that is only its document.
#[derive(Serialize)]
struct Case {
    #[serde(skip)]
    document: Document,
}

impl Present for Case {
    fn present(&self) -> Document {
        self.document.clone()
    }
}

fn case(document: Document) -> Case {
    Case { document }
}

fn headers_table() -> Document {
    Document::new().table(
        Table::new(["id", "title", "age"])
            .row(["A-1", "Ship the release", "3"])
            .row(["A-2", "Fix the parser", "12"]),
    )
}

fn plain_table() -> Document {
    Document::new().table(
        Table::headless([Column::untitled(), Column::untitled()])
            .rows([("alpha", "1"), ("beta", "2")]),
    )
}

fn fields() -> Document {
    Document::new().fields(
        Fields::new()
            .row("pending", "2")
            .row("latest", Text::new().id("A-1").text(" shipped")),
    )
}

fn report() -> Document {
    let notes = Section::new("Notes", Document::new().paragraph("Nothing else."));
    let open = Section::new(
        "Open rows",
        Document::new()
            .table(Table::new(["id", "title"]).row(["A-1", "Ship"]))
            .notice(Notice::new(NoticeLevel::Warning, "one row is stale").code("stale-row"))
            .fields(Fields::new().row("rows", "1"))
            .section(notes),
    );
    Document::new()
        .heading("Ledger report")
        .paragraph("One row is open.")
        .verbatim(indoc! {"
            Run:
                ```sh
                qctl status
                ```
        "})
        .section(open)
        .rule(Some(Text::plain("End")))
        .notice(Notice::new(NoticeLevel::Success, "done"))
        .notice(Notice::new(
            NoticeLevel::Error,
            indoc! {"
                line one
                line two"},
        ))
}

fn hostile() -> Document {
    Document::new()
        .table(
            Table::dynamic(["name", "value"])
                .row(["tab", "a\tb"])
                .row(["quote", r#"say "hi""#])
                .row(["comma", "x,y"])
                .row(["pipe", "p|q"])
                .row(["escaped pipe", "p\\|q"])
                .row(["backslash", "c:\\dir"])
                .row([
                    "break",
                    indoc! {"
                        line1
                        line2"},
                ])
                .row(["html break", "a<br>b"])
                .row(["entity", "x &lt; y"])
                .row(["clear screen", "a\u{1b}[2Jb"])
                .row(["clipboard", "a\u{1b}]52;c;aGk=\u{7}b"])
                .row(["bidi", "a\u{202e}b"])
                .row(["separator", "a\u{2028}b"])
                .row(["short"]),
        )
        .fields(Fields::new().row("a\tkey", "a\\tb\r\nc"))
}

#[expect(
    clippy::unwrap_used,
    reason = "a test helper: a failure here is the calling test failing"
)]
fn written(format: &'static dyn Format, document: Document) -> String {
    let captured = View::new(format, ColorMode::Always)
        .capture(&case(document))
        .unwrap();
    assert_eq!(
        captured.stream(),
        Destination::Stdout,
        "expected stdout stream"
    );
    captured.text().to_owned()
}

#[derive(Clone, Copy)]
enum TabularFormat {
    Tsv,
    Csv,
    Markdown,
}

impl TabularFormat {
    const fn name(self) -> &'static str {
        match self {
            Self::Tsv => "tsv",
            Self::Csv => "csv",
            Self::Markdown => "markdown",
        }
    }

    const fn writer(self) -> &'static dyn Format {
        match self {
            Self::Tsv => &TSV,
            Self::Csv => &CSV,
            Self::Markdown => &MARKDOWN,
        }
    }
}

#[derive(Clone, Copy)]
enum TabularCase {
    Headers,
    Plain,
    Fields,
    Report,
    Hostile,
}

impl TabularCase {
    const fn name(self) -> &'static str {
        match self {
            Self::Headers => "headers",
            Self::Plain => "plain",
            Self::Fields => "fields",
            Self::Report => "report",
            Self::Hostile => "hostile",
        }
    }

    fn build(self) -> Document {
        match self {
            Self::Headers => headers_table(),
            Self::Plain => plain_table(),
            Self::Fields => fields(),
            Self::Report => report(),
            Self::Hostile => hostile(),
        }
    }
}

#[rstest::rstest]
fn every_format_on_every_case_is_a_reviewed_snapshot(
    #[values(TabularFormat::Tsv, TabularFormat::Csv, TabularFormat::Markdown)]
    tabular_format: TabularFormat,
    #[values(
        TabularCase::Headers,
        TabularCase::Plain,
        TabularCase::Fields,
        TabularCase::Report,
        TabularCase::Hostile
    )]
    tabular_case: TabularCase,
) {
    let format = tabular_format.name();
    let name = tabular_case.name();
    let text = written(tabular_format.writer(), tabular_case.build());
    let unsafe_character = text
        .chars()
        .find(|c| is_unsafe(*c) && !matches!(c, '\t' | '\n' | '\r'));
    assert_eq!(unsafe_character, None, "{format} {name}: {text:?}");
    insta::with_settings!({
        filters => vec![("\r", "<CR>")],
    }, {
        insta::assert_snapshot!(format!("{format}_{name}"), text);
    });
}

#[test]
fn a_tsv_cell_with_a_tab_stays_on_one_line() {
    let text = written(
        &TSV,
        Document::new().table(Table::new(["k", "v"]).row(["a\tb", "c"])),
    );
    assert_eq!(
        text,
        indoc! {"
            k\tv
            a\\tb\tc
        "}
    );
}

#[test]
fn a_csv_field_with_a_comma_and_quotes_is_quoted() {
    let text = written(
        &CSV,
        Document::new().table(Table::new(["k"]).row([r#"a, "b""#])),
    );
    assert_eq!(text, "k\r\n\"a, \"\"b\"\"\"\r\n");
}

#[test]
fn a_record_of_one_empty_field_is_not_a_blank_line_in_csv() {
    let document =
        || Document::new().table(Table::headless([Column::untitled()]).rows([("",), ("x",)]));
    assert_eq!(written(&CSV, document()), "\"\"\r\nx\r\n");
    assert_eq!(
        written(
            &CSV,
            Document::new()
                .table(Table::headless([Column::untitled(), Column::untitled()]).row(("", "")))
        ),
        ",\r\n"
    );
    assert_eq!(
        written(&TSV, document()),
        indoc! {"

            x
        "}
    );
}

#[test]
fn a_markdown_cell_escapes_so_each_value_reads_back() {
    let document = Document::new().table(
        Table::new(["a", "b", "c", "d", "e", "f"])
            .row(["p|q", "p\\|q", "a<br>b", "a\r\nb", "x &lt; y", "x & y"]),
    );
    assert_eq!(
        written(&MARKDOWN, document),
        indoc! {r"
            | a | b | c | d | e | f |
            | --- | --- | --- | --- | --- | --- |
            | p\|q | p\\\|q | a&lt;br>b | a<br>b | x &amp;lt; y | x &amp; y |
        "}
    );
}

#[test]
fn markdown_ends_in_one_line_feed_and_a_titled_rule_is_not_a_heading() {
    let document = Document::new()
        .paragraph("text")
        .rule(Some(Text::plain("End")));
    assert_eq!(
        written(&MARKDOWN, document),
        indoc! {"
            text

            **End**

            ---
        "}
    );
}

#[test]
fn a_markdown_title_stays_on_one_line_and_an_empty_one_is_not_written() {
    let document = Document::new()
        .heading("one\ntwo\r\nthree")
        .section(Section::new("  \n", Document::new().paragraph("body")))
        .rule(Some(Text::plain(indoc! {"
            \x20
            \x20"})))
        .rule(Some(Text::plain(indoc! {"
            a
            b"})));
    assert_eq!(
        written(&MARKDOWN, document),
        indoc! {"
            # one two three

            body

            ---

            **a b**

            ---
        "}
    );
}

#[test]
fn every_line_of_a_markdown_notice_stays_quoted() {
    let document =
        Document::new().notice(Notice::new(NoticeLevel::Error, "one\r# two\r\n---\nthree"));
    assert_eq!(
        written(&MARKDOWN, document),
        indoc! {"
            > **error**: one
            > # two
            > ---
            > three
        "}
    );
}

#[test]
fn a_block_that_writes_nothing_adds_no_blank_line() {
    let document = || {
        Document::new()
            .table(Table::new(["a"]).row(["1"]))
            .paragraph("left out of csv")
            .notice(Notice::new(NoticeLevel::Warning, "left out of csv"))
            .rule(None)
            .table(Table::new(["b"]).row(["2"]))
    };
    assert_eq!(written(&CSV, document()), "a\r\n1\r\n\r\nb\r\n2\r\n");
    assert_eq!(
        written(&TSV, document()),
        indoc! {"
            a
            1

            left out of csv

            warning\tleft out of csv

            b
            2
        "}
    );
}

#[rstest::rstest]
#[case::tsv("tsv", &TSV)]
#[case::csv("csv", &CSV)]
#[case::markdown("markdown", &MARKDOWN)]
fn an_empty_document_writes_nothing(#[case] name: &str, #[case] format: &'static dyn Format) {
    assert_eq!(written(format, Document::new()), "", "{name}");
    assert_eq!(
        written(format, Document::new().table(Table::dynamic_headless())),
        "",
        "{name}"
    );
}

#[rstest::rstest]
#[case::tsv("tsv", &TSV)]
#[case::csv("csv", &CSV)]
#[case::markdown("markdown", &MARKDOWN)]
fn the_tabular_formats_are_machine_formats_with_no_shorthand(
    #[case] name: &str,
    #[case] format: &'static dyn Format,
) {
    assert!(format.machine(), "{name}");
    assert_eq!(format.shorthand(), None, "{name}");
    assert_eq!(format.name().as_str(), name);
}

#[test]
fn the_built_in_set_pipes_tsv_and_shows_pretty_on_a_terminal() {
    let formats = Formats::builtin();
    assert_eq!(
        formats.names().collect::<Vec<_>>(),
        [
            FormatName::PRETTY,
            FormatName::JSON,
            FormatName::TSV,
            FormatName::CSV,
            FormatName::MARKDOWN
        ]
    );
    let unset = View::requested(None, ColorMode::Never);
    assert_eq!(
        unset.resolve(&formats, true).unwrap().format(),
        FormatName::PRETTY
    );
    assert_eq!(
        unset.resolve(&formats, false).unwrap().format(),
        FormatName::TSV
    );
    let kept = Formats::builtin().piped_default(FormatName::PRETTY);
    assert_eq!(
        unset.resolve(&kept, false).unwrap().format(),
        FormatName::PRETTY
    );
}

#[test]
fn quiet_hides_a_default_tsv_but_not_a_named_one() {
    let formats = Formats::builtin();
    let unset = View::requested(None, ColorMode::Never).quiet(true);
    let defaulted = unset.resolve(&formats, false).unwrap();
    let named = View::requested(Some(FormatName::TSV), ColorMode::Never)
        .quiet(true)
        .resolve(&formats, false)
        .unwrap();
    let status = case(fields());
    assert_eq!(
        defaulted.capture(&status).unwrap().stream(),
        Destination::None
    );
    assert_eq!(
        named.capture(&status).unwrap().stream(),
        Destination::Stdout
    );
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
    /// List rows.
    List,
    /// Fail with a message.
    Fail,
}

const CHILD: Scope = Scope::new("CTL_CORE_TABULAR_CHILD", "tabular");

fn run(formats: Formats, args: &[&str]) -> ExitCode {
    App::<Toy>::new("toy")
        .formats(formats)
        .view(|toy| toy.output.view())
        .run_from(
            iter::once("toy").chain(args.iter().copied()),
            |toy| match toy.command {
                Cmd::List => Ok(case(headers_table())),
                Cmd::Fail => Err(anyhow!("ledger missing")),
            },
        )
}

#[test]
fn a_pipe_reads_tsv_when_no_format_is_named() {
    let Some(output) = child::in_child(
        CHILD,
        "a_pipe_reads_tsv_when_no_format_is_named",
        &[("CLICOLOR_FORCE", "1"), ("FORCE_COLOR", "3")],
    ) else {
        assert_eq!(
            child::case(|| run(Formats::builtin(), &["list"])),
            ExitCode::SUCCESS
        );
        return;
    };
    let stdout = child::case_stdout(&output);
    assert!(stdout.starts_with("id\ttitle\tage\n"), "{stdout:?}");
    assert!(!stdout.contains('\u{1b}'), "{stdout:?}");
}

#[test]
fn a_format_variable_names_csv_over_the_piped_default() {
    let Some(output) = child::in_child(
        CHILD,
        "a_format_variable_names_csv_over_the_piped_default",
        &[("TOY_FORMAT", "csv")],
    ) else {
        assert_eq!(
            child::case(|| run(Formats::builtin(), &["list"])),
            ExitCode::SUCCESS
        );
        return;
    };
    assert_eq!(
        child::case_stdout(&output),
        "id,title,age\r\nA-1,Ship the release,3\r\nA-2,Fix the parser,12\r\n"
    );
}

#[test]
fn a_failure_in_csv_writes_the_error_form_to_stderr_and_nothing_to_stdout() {
    let Some(output) = child::in_child(
        CHILD,
        "a_failure_in_csv_writes_the_error_form_to_stderr_and_nothing_to_stdout",
        &[],
    ) else {
        assert_eq!(
            child::case(|| run(Formats::builtin(), &["fail", "--format", "csv"])),
            ExitCode::FAILURE
        );
        return;
    };
    assert_eq!(child::case_stdout(&output), "");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("toy: ledger missing\n"), "{stderr}");
    assert!(!stderr.contains('\u{1b}'), "{stderr}");
}

#[test]
fn a_cli_that_keeps_pretty_when_piped_prints_the_colourless_table() {
    let Some(output) = child::in_child(
        CHILD,
        "a_cli_that_keeps_pretty_when_piped_prints_the_colourless_table",
        &[],
    ) else {
        let formats = Formats::builtin().piped_default(FormatName::PRETTY);
        assert_eq!(child::case(|| run(formats, &["list"])), ExitCode::SUCCESS);
        return;
    };
    let stdout = child::case_stdout(&output);
    assert!(!stdout.contains('\u{1b}'), "{stdout:?}");
    insta::assert_snapshot!("pretty_when_piped", stdout);
}

fn assert_forced_colour_machine_format_writes_no_escape(
    test: &str,
    format: &str,
    expected_marker: &str,
) {
    let Some(output) = child::in_child(
        CHILD,
        test,
        &[("CLICOLOR_FORCE", "1"), ("FORCE_COLOR", "3")],
    ) else {
        child::case(|| {
            let args = ["list", "--format", format, "--color", "always"];
            assert_eq!(
                run(Formats::builtin(), &args),
                ExitCode::SUCCESS,
                "{format}"
            );
        });
        return;
    };
    let stdout = child::case_stdout(&output);
    assert!(!stdout.contains('\u{1b}'), "{format}: {stdout:?}");
    assert!(
        stdout.contains(expected_marker),
        "{expected_marker}: {stdout:?}"
    );
}

#[test]
fn forced_colour_writes_no_escape_in_json() {
    assert_forced_colour_machine_format_writes_no_escape(
        "forced_colour_writes_no_escape_in_json",
        "json",
        "{}\n",
    );
}

#[test]
fn forced_colour_writes_no_escape_in_tsv() {
    assert_forced_colour_machine_format_writes_no_escape(
        "forced_colour_writes_no_escape_in_tsv",
        "tsv",
        "id\ttitle",
    );
}

#[test]
fn forced_colour_writes_no_escape_in_csv() {
    assert_forced_colour_machine_format_writes_no_escape(
        "forced_colour_writes_no_escape_in_csv",
        "csv",
        "id,title",
    );
}

#[test]
fn forced_colour_writes_no_escape_in_markdown() {
    assert_forced_colour_machine_format_writes_no_escape(
        "forced_colour_writes_no_escape_in_markdown",
        "markdown",
        "| id | title |",
    );
}

#[test]
fn markdown_aligned_tables_pad_columns_deterministically() {
    let document = doc! {
        table {
            head { code("Kind"), numeric("Exit code"), "Description" }
            row { "conflict", "3", { "Duplicate key in " code("pm.lock") } }
            row { "io", "1", "Read 日本語 manifest" }
        }
        fields {
            "mode" => { code("fast") },
            "workspace_root" => "/var/lib/runner",
        }
    };
    let via_format = written(&MARKDOWN_ALIGNED, document.clone());
    let via_doc = document.to_markdown_with(MarkdownOptions::new().aligned_tables());
    assert_eq!(
        via_format, via_doc,
        "format and Document::to_markdown_with agree"
    );
    insta::assert_snapshot!("markdown_aligned_tables", via_doc);
}
