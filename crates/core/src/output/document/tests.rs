use std::num::NonZeroU16;

use super::{
    Block, CodeBlock, Column, Document, Fields, List, ListEntry, ListMarker, Notice, NoticeLevel,
    Role, Span, Table, Text,
};

#[test]
fn fluent_document_preserves_semantics() {
    let document = Document::new()
        .heading("status")
        .fields(Fields::new().row("pending", "2"))
        .table(Table::new([Column::code("id"), Column::text("title")]).row(("A-1", "Ship")))
        .bullets(["first item", "second item"])
        .code_block("sh", "pm verify")
        .notice(Notice::new(NoticeLevel::Warning, "stale"));

    assert_eq!(document.blocks().len(), 6);
    assert!(matches!(document.blocks()[3], Block::List(_)));
    assert!(matches!(document.blocks()[4], Block::Code(_)));
    let code = Text::new().code("--force").text(" writes");
    assert_eq!(code.spans()[0].role(), Role::Code);
    assert_eq!(code.spans()[1].role(), Role::Plain);
}

#[test]
fn typed_columns_preserve_roles_alignment_and_shares() {
    let share = NonZeroU16::new(3).unwrap_or(NonZeroU16::MIN);
    let table: Table = Table::new([
        Column::id("id"),
        Column::text("title").ellipsis().share(share),
        Column::numeric("age"),
        Column::code("command"),
    ])
    .rows([("A-1", "Ship the release", "3", "ver bump")])
    .into();

    assert_eq!(table.cell_role_for(0), Some(Role::Id));
    assert_eq!(table.cell_role_for(1), None);
    assert_eq!(table.cell_role_for(3), Some(Role::Code));
    assert!(table.is_ellipsis_column(1));
    assert!(!table.is_ellipsis_column(0));
    assert!(table.is_numeric_column(2));
    assert_eq!(table.column_share_for(1), Some(share));
}

#[test]
fn uniform_table_cell_role_applies_to_all_unmarked_columns() {
    let table: Table = Table::new(["Preset", "Directory", "Environment variable"])
        .cell_role(Role::Code)
        .rows([
            ("nu", "nu", "NU_LIB_DIRS"),
            ("skills", "skills", "PM_SKILLS_DIR"),
        ])
        .into();

    assert_eq!(table.cell_role_for(0), Some(Role::Code));
    assert_eq!(table.cell_role_for(1), Some(Role::Code));
    assert_eq!(table.cell_role_for(2), Some(Role::Code));
    assert_eq!(table.rows().len(), 2);
}

#[test]
fn list_and_code_block_preserve_structure() {
    let list = List::numbered()
        .entry(Text::from([Span::plain("Run "), Span::code("pm verify")]))
        .entry(
            ListEntry::new("Prune store")
                .code(CodeBlock::new("sh", "pm store gc"))
                .bullets(["dry run first"]),
        );
    assert_eq!(list.marker(), ListMarker::Numbered);
    assert_eq!(list.entries().len(), 2);
    assert_eq!(list.entries()[1].body().blocks().len(), 2);
}

#[test]
fn doc_and_text_macros_build_structured_trees() {
    use super::{doc, text};

    let projections = doc! {
        table(code) {
            head { "Preset", "Directory", "Environment variable" }
            row { "nu", "nu", "NU_LIB_DIRS" }
            row { "kiban", "kiban", "KIBAN_PACKS_DIR" }
            row { "skills", "skills", "PM_SKILLS_DIR" }
            row { "assets", "assets", "PM_ASSETS_DIR" }
        }
        p {
            "Use " code { "pm env --shell sh|nu|json" }
            " to print exports for every active projection, or "
            code { "pm path --projection <name>" } " for a single path."
        }
    };
    assert_eq!(projections.blocks().len(), 2);
    assert!(matches!(projections.blocks()[0], Block::Table(_)));
    assert!(matches!(projections.blocks()[1], Block::Paragraph(_)));

    let store = doc! {
        ul {
            li { "Run " code { "pm verify" } " to re-hash every materialized store tree against " code { "pm.lock" } "." }
            li { "Run " code { "pm store status" } " to inspect store disk usage and active root counts." }
            li {
                "Run " code("pm store gc --dry-run") " before " code("pm store gc")
                " to prune unused store trees and dead root links."
                code_block("sh") { "pm store gc --dry-run" }
            }
        }
    };
    assert_eq!(store.blocks().len(), 1);
    assert!(matches!(
        &store.blocks()[0],
        Block::List(list) if list.entries().len() == 3 && list.entries()[2].body().blocks().len() == 1
    ));

    let items = [("a", "first"), ("b", "second")];
    let flag = true;
    let rich = doc! {
        h { "Overview" }
        fields {
            "mode" => "strict",
            "hint" => { "Pass " code { "--json" } " for scripts." },
        }
        table {
            head { code("Key"), "Label" }
            @for ((k, v) in items) {
                row { k, v }
            }
        }
        @if (flag) {
            notice(warning, "stale") { "Refresh before " strong { "publishing" } "." }
        }
        rule;
        section("Next") {
            ol {
                li { "Check " em { "everything" } "." }
            }
        }
    };
    assert_eq!(rich.blocks().len(), 6);

    let inline = text! { "Status: " success { "ok" } " (" muted { "cached" } ")" };
    assert_eq!(inline.spans().len(), 5);
    assert_eq!(inline.spans()[1].role(), Role::Success);
    assert_eq!(inline.spans()[3].role(), Role::Muted);
}

#[cfg(feature = "view")]
#[test]
fn doc_macro_projects_to_clean_gfm_markdown() {
    use indoc::indoc;

    use super::doc;

    let projections = doc! {
        table(code) {
            head { "Preset", "Directory", "Environment variable" }
            row { "nu", "nu", "NU_LIB_DIRS" }
            row { "skills", "skills", "PM_SKILLS_DIR" }
        }
        p {
            "Use " code { "pm env --shell sh|nu|json" }
            " to print exports, or " code { "pm path --projection <name>" } "."
        }
    };
    assert_eq!(
        projections.to_markdown(),
        indoc! {"
            | Preset | Directory | Environment variable |
            | --- | --- | --- |
            | `nu` | `nu` | `NU_LIB_DIRS` |
            | `skills` | `skills` | `PM_SKILLS_DIR` |

            Use `pm env --shell sh|nu|json` to print exports, or `pm path --projection <name>`.
        "}
    );

    let store = doc! {
        ul {
            li { "Run " code { "pm verify" } " against " code { "pm.lock" } "." }
            li {
                "Run " code("pm store gc --dry-run") " first."
                code_block("sh") { "pm store gc --dry-run" }
            }
        }
    };
    assert_eq!(
        store.to_markdown(),
        indoc! {"
            - Run `pm verify` against `pm.lock`.
            - Run `pm store gc --dry-run` first.

              ```sh
              pm store gc --dry-run
              ```
        "}
    );

    let edge_url = super::Link::new("https://example.test/a(b)|c").expect("valid link");
    let table_edges = doc! {
        table {
            head { code("Command"), "Docs" }
            row {
                "pm path --projection <name> & a|b",
                { link(&edge_url) { "ref" } },
            }
        }
    };
    assert_eq!(
        table_edges.to_markdown(),
        indoc! {r"
            | Command | Docs |
            | --- | --- |
            | `pm path --projection <name> & a\|b` | [ref](<https://example.test/a(b)\|c>) |
        "}
    );
}

#[test]
fn document_ast_constructors_and_conversions_work() {
    use super::{Link, Section, doc, text};

    let url = Link::new("https://example.com").expect("valid link");
    let spans = [
        Span::plain("a"),
        Span::code("b"),
        Span::id("c"),
        Span::metavar("d"),
        Span::muted("e"),
        Span::strong("f"),
        Span::emphasis("g"),
        Span::linked(Role::Plain, "h", url.clone()),
        Span::from("i"),
        Span::from("j".to_owned()),
    ];
    let collected: Text = spans.into_iter().collect();
    assert_eq!(collected.spans().len(), 10);
    assert!(!collected.is_empty());
    assert!(Text::new().is_empty());

    let fluent = Text::new()
        .text("p")
        .code("c")
        .id("i")
        .metavar("m")
        .muted("u")
        .success("s")
        .warning("w")
        .error("e")
        .strong("b")
        .emphasis("em")
        .append(Span::plain("x"))
        .append_role(Role::Code, Text::plain("y"))
        .append_link(&url, Text::plain("z"))
        .file_link(Role::Plain, "root", "/tmp")
        .expect("absolute path links");
    assert_eq!(fluent.spans().len(), 14);

    let linked = text! {
        link(&url) { "docs" } " "
        link("https://agentskills.io/spec", "spec") " "
        plain("raw") " " plain { "wrapped" } " "
        id("A-1") " " metavar("<FILE>") " "
        strong("bold") " " em("em") " "
        code(["-c", "-d"]) " " code(["-p", "-P"], "/") " "
        warning("w") " " error("e") " " heading("h") br;
        "next line"
    };
    super::dsl::inline::plain();
    super::dsl::inline::code();
    super::dsl::inline::id();
    super::dsl::inline::metavar();
    super::dsl::inline::muted();
    super::dsl::inline::strong();
    super::dsl::inline::em();
    super::dsl::inline::success();
    super::dsl::inline::warning();
    super::dsl::inline::error();
    super::dsl::inline::heading();
    super::dsl::inline::link();
    super::dsl::inline::br();
    assert_eq!(
        Link::from_static("https://agentskills.io").as_str(),
        "https://agentskills.io"
    );
    assert_eq!(linked.spans().first().and_then(Span::link), Some(&url));
    assert!(linked.spans().iter().any(|s| s.role() == Role::LineBreak));

    let entry = ListEntry::new("lead")
        .paragraph("follow up")
        .code_block("sh", "echo hi")
        .table(Table::plain::<2>().row(("a", "b")))
        .notice(Notice::new(NoticeLevel::Success, "ok"))
        .numbered(["step one"]);
    assert_eq!(entry.body().blocks().len(), 5);
    assert!(!List::from_bullets([entry]).is_empty());
    assert!(!List::from_numbered(["one", "two"]).is_empty());
    assert!(List::bullets().is_empty());
    assert_eq!(CodeBlock::plain("plain").language(), None);
    assert_eq!(CodeBlock::new("  ", "plain").language(), None);

    let combined = doc! {
        (CodeBlock::plain("raw"))
        (List::from_bullets(["x"]))
        (Fields::new().row("k", "v"))
        (Table::new([Column::text("a")]).row(("1",)))
        (Table::new([Column::text("b")]).row(("2",)).build())
        (Section::new("s", CodeBlock::plain("body")))
        (Notice::new(NoticeLevel::Warning, "note"))
        (Document::new().rule(None))
        verbatim { "keep" }
        rule { "split" }
        section { code { "cmd" } } {
            p { "body" }
        }
    };
    assert_eq!(combined.blocks().len(), 11);
    if let Block::Rule(rule) = combined.blocks()[7].clone() {
        let from_rule: Document = rule.into();
        assert_eq!(from_rule.blocks().len(), 1);
    }
}

#[test]
fn into_spans_dispatches_single_values_and_collections_with_custom_separators() {
    use std::borrow::Cow;

    use super::text;

    let owned = String::from("--json");
    let cow: Cow<'_, str> = Cow::Borrowed("--quiet");
    let slice: &[&str] = &["alpha", "beta"];
    let vec_items = vec!["one".to_owned(), "two".to_owned()];

    let joined = text! {
        code("pm.lock") " | "
        code(&owned) " | "
        code(cow) " | "
        code(["-c", "-d"]) " | "
        code(slice) " | "
        code(&vec_items) " | "
        code(["-p", "-P"], "/") " | "
        code(["a", "b"], "")
    };

    let code_texts: Vec<&str> = joined
        .spans()
        .iter()
        .filter(|span| span.role() == Role::Code)
        .map(Span::text)
        .collect();
    assert_eq!(
        code_texts,
        vec![
            "pm.lock", "--json", "--quiet", "-c", "-d", "alpha", "beta", "one", "two", "-p", "-P",
            "a", "b",
        ]
    );
    let plain_texts: Vec<&str> = joined
        .spans()
        .iter()
        .filter(|span| span.role() == Role::Plain)
        .map(Span::text)
        .collect();
    assert_eq!(
        plain_texts,
        vec![
            " | ", " | ", " | ", ", ", " | ", ", ", " | ", ", ", " | ", "/", " | ",
        ]
    );
}

#[test]
fn code_block_dedent_and_verbatim_preserve_expected_indentation() {
    use indoc::indoc;

    use super::doc;

    let indented = indoc! {r#"

            [projections]
              default = "nu"
    "#};
    let expected = indoc! {r#"
        [projections]
          default = "nu""#};
    let runtime = CodeBlock::dedent("toml", indented);
    let plain_runtime = CodeBlock::dedent_plain(indented);
    assert_eq!(runtime.source(), expected);
    assert_eq!(plain_runtime.source(), expected);

    let doc_blocks = doc! {
        code_block("toml") { indented }
        code_block(verbatim "toml") { "    keep" }
        code_block { indented }
        code_block(verbatim) { "  raw" }
    };
    assert_eq!(doc_blocks.blocks().len(), 4);
    assert_eq!(
        doc_blocks.blocks()[0],
        Block::Code(CodeBlock::new("toml", expected))
    );
    assert_eq!(
        doc_blocks.blocks()[1],
        Block::Code(CodeBlock::new("toml", "    keep"))
    );
    assert_eq!(
        doc_blocks.blocks()[2],
        Block::Code(CodeBlock::plain(expected))
    );
    assert_eq!(
        doc_blocks.blocks()[3],
        Block::Code(CodeBlock::plain("  raw"))
    );
}

#[cfg(feature = "view")]
#[test]
fn hard_line_breaks_project_cleanly_across_markdown_pretty_and_tsv() {
    use indoc::indoc;

    use super::doc;
    use crate::color::ColorMode;
    use crate::format::{MARKDOWN, PRETTY, TSV};
    use crate::view::{Present, View};

    struct Sample(Document);
    impl serde::Serialize for Sample {
        fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            serializer.serialize_unit()
        }
    }
    impl Present for Sample {
        fn present(&self) -> Document {
            self.0.clone()
        }
    }

    let doc = doc! {
        h { "Title" br; "line" }
        p { "First line." br; "Second line." }
        ul {
            li { "Lead line." br; "Continuation line." }
        }
        table {
            head { code("Flag"), "Description" }
            row { "--env", { "Line A." br; "Line B." } }
        }
    };

    let md = View::new(&MARKDOWN, ColorMode::Never)
        .capture(&Sample(doc.clone()))
        .expect("capture markdown");
    assert_eq!(
        md.text(),
        indoc! {r"
            # Title line

            First line.\
            Second line.

            - Lead line.\
              Continuation line.

            | Flag | Description |
            | --- | --- |
            | `--env` | Line A.<br>Line B. |
        "}
    );

    let pretty = View::new(&PRETTY, ColorMode::Never)
        .width(80)
        .capture(&Sample(doc.clone()))
        .expect("capture pretty");
    assert_eq!(
        pretty.text(),
        indoc! {"
            Title
            line

            First line.
            Second line.

            · Lead line.
              Continuation line.

            ┌───────┬─────────────┐
            │ Flag  ┆ Description │
            ╞═══════╪═════════════╡
            │ --env ┆ Line A.     │
            │       ┆ Line B.     │
            └───────┴─────────────┘
        "}
    );

    let tsv = View::new(&TSV, ColorMode::Never)
        .capture(&Sample(doc))
        .expect("capture tsv");
    assert_eq!(
        tsv.text(),
        indoc! {r"
            First line.
            Second line.

            Lead line.
            Continuation line.

            Flag	Description
            --env	Line A.\nLine B.
        "}
    );
}
