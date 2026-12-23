//! A linked span in a document: written as an OSC 8 hyperlink only by the
//! pretty output with colour forced, and as its text alone everywhere else.
use ctl_core::document::{Link, LinkError, Role, Span as DocumentSpan};
use ctl_core::format::{JSON, MARKDOWN, PRETTY, TSV};
use ctl_core::{ColorMode, Document, Present, RenderOptions, Table, Text, View};
use indoc::indoc;
use serde::Serialize;

const URL: &str = "https://example.test/releases/tag/pkg@1.2.3";
const OPEN: &str = "\u{1b}]8;;https://example.test/releases/tag/pkg@1.2.3\u{1b}\\";
const CLOSE: &str = "\u{1b}]8;;\u{1b}\\";

#[expect(
    clippy::panic,
    reason = "test fixture helper panics on invalid static URL"
)]
fn release() -> Link {
    match Link::new(URL) {
        Ok(link) => link,
        Err(error) => panic!("{error}"),
    }
}

fn render(document: &Document, color: ColorMode, width: u16) -> String {
    document.render(RenderOptions::new(color).width(width))
}

#[derive(Serialize)]
struct Released {
    package: &'static str,
    notes: &'static str,
}

impl Present for Released {
    fn present(&self) -> Document {
        let notes = Text::new().link(Role::Plain, self.notes, release());
        Document::new()
            .table(Table::new(["package", "notes"]).row([Text::plain(self.package), notes]))
    }
}

const RELEASED: Released = Released {
    package: "pkg",
    notes: "1.2.3 notes",
};

#[test]
fn a_linked_span_is_a_hyperlink_when_colour_is_forced() {
    let document = Document::new().paragraph(Text::new().text("see ").link(
        Role::Plain,
        "the notes",
        release(),
    ));
    assert_eq!(
        render(&document, ColorMode::Always, 80),
        format!("see {OPEN}the notes{CLOSE}\n")
    );
}

#[test]
fn a_linked_span_is_its_text_without_colour() {
    let document = Document::new().paragraph(Text::new().text("see ").link(
        Role::Plain,
        "the notes",
        release(),
    ));
    assert_eq!(render(&document, ColorMode::Never, 80), "see the notes\n");
    assert_eq!(render(&document, ColorMode::Auto, 80), "see the notes\n");
}

#[test]
fn a_linked_paragraph_wraps_with_the_link_on_each_line_and_the_same_widths() {
    let document = Document::new().paragraph(Text::new().link(
        Role::Plain,
        "the release notes for this version of the package",
        release(),
    ));
    let linked = render(&document, ColorMode::Always, 16);
    let plain = render(&document, ColorMode::Never, 16);
    assert_eq!(linked.lines().count(), plain.lines().count());
    assert!(linked.lines().count() > 2, "{linked}");
    assert!(
        linked
            .lines()
            .all(|line| line.starts_with(OPEN) && line.ends_with(CLOSE)),
        "{linked:?}"
    );
    assert_eq!(linked.replace(OPEN, "").replace(CLOSE, ""), plain);
}

#[test]
fn a_linked_cell_keeps_its_link_inside_a_table() {
    let rendered = render(&RELEASED.present(), ColorMode::Always, 80);
    assert!(
        rendered.contains(&format!("┆ {OPEN}1.2.3 notes{CLOSE} │")),
        "{rendered:?}"
    );
    let plain = render(&RELEASED.present(), ColorMode::Never, 80);
    assert_eq!(
        plain,
        indoc! {"
            ┌─────────┬─────────────┐
            │ package ┆ notes       │
            ╞═════════╪═════════════╡
            │ pkg     ┆ 1.2.3 notes │
            └─────────┴─────────────┘
        "}
    );
}

#[test]
fn pretty_without_colour_carries_no_escape_even_when_linked() {
    let captured = View::new(&PRETTY, ColorMode::Never)
        .width(60)
        .capture(&RELEASED)
        .unwrap();
    assert!(captured.text().contains("1.2.3 notes"));
    assert!(!captured.text().contains('\u{1b}'), "{:?}", captured.text());
}

#[test]
fn json_prints_the_value_and_never_the_link() {
    let captured = View::new(&JSON, ColorMode::Always)
        .capture(&RELEASED)
        .unwrap();
    assert_eq!(
        captured.text(),
        indoc! {r#"
            {
              "package": "pkg",
              "notes": "1.2.3 notes"
            }
        "#}
    );
}

#[test]
fn tsv_prints_plain_text_and_markdown_emits_gfm_link() {
    let tsv = View::new(&TSV, ColorMode::Always)
        .capture(&RELEASED)
        .unwrap();
    assert_eq!(
        tsv.text(),
        indoc! {"
            package\tnotes
            pkg\t1.2.3 notes
        "}
    );

    let markdown = View::new(&MARKDOWN, ColorMode::Always)
        .capture(&RELEASED)
        .unwrap();
    assert_eq!(
        markdown.text(),
        indoc! {"
            | package | notes |
            | --- | --- |
            | pkg | [1.2.3 notes](https://example.test/releases/tag/pkg@1.2.3) |
        "}
    );
}

#[test]
fn a_span_exposes_its_link() {
    let text = Text::new().text("a").link(Role::Id, "b", release());
    let links: Vec<Option<&Link>> = text.spans().iter().map(DocumentSpan::link).collect();
    assert_eq!(links, [None, Some(&release())]);
}

#[test]
fn a_file_link_encodes_the_path_and_refuses_a_relative_one() {
    let text = Text::new()
        .file_link(Role::Metavar, "report", "/var/log/my report.txt")
        .unwrap();
    assert_eq!(
        text.spans()[0].link().map(Link::as_str),
        Some("file:///var/log/my%20report.txt")
    );
    assert_eq!(
        Text::new()
            .file_link(Role::Metavar, "report", "my report.txt")
            .unwrap_err(),
        LinkError::RelativePath
    );
}
