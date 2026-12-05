//! Shared deterministic fixtures for `ctl-core-bench`.

use std::fmt;
use std::hint::black_box;

use ctl_core::prelude::{ColorMode, Document, Fields, RenderOptions, Section, Table};
use ctl_input::{Format, Input, JSON, JSONC, TOML, YAML};
use ctl_text::{Context, Renderable, Text, text_width};
use indoc::indoc;
use serde::Deserialize;

/// Sample package schema parsed across all four `ctl-input` formats.
#[derive(Debug, Deserialize)]
pub struct SampleConfig {
    /// Declared workspace packages.
    pub packages: Vec<SamplePackage>,
}

/// One package row inside [`SampleConfig`].
#[derive(Debug, Deserialize)]
pub struct SamplePackage {
    /// Package name.
    pub name: String,
    /// Relative manifest path.
    pub path: String,
    /// Publish target.
    pub publish: String,
}

/// Owned input text paired with its built-in format.
pub struct InputCase {
    /// Virtual file name.
    pub name: &'static str,
    /// Raw document text.
    pub body: String,
    /// Built-in format parser.
    pub format: &'static dyn Format,
}

impl fmt::Debug for InputCase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InputCase")
            .field("name", &self.name)
            .field("body_len", &self.body.len())
            .finish_non_exhaustive()
    }
}

/// Builds a realistic configuration payload for `format_name`.
///
/// # Panics
///
/// Panics if `format_name` is unknown.
#[must_use]
pub fn setup_input_case(format_name: &'static str) -> InputCase {
    match format_name {
        "toml" => InputCase {
            name: "ver.toml",
            body: indoc! {r#"
                [[packages]]
                name = "ctl-core"
                path = "crates/core/Cargo.toml"
                publish = "cargo"

                [[packages]]
                name = "ctl-input"
                path = "crates/input/Cargo.toml"
                publish = "cargo"

                [[packages]]
                name = "ctl-layout"
                path = "crates/layout/Cargo.toml"
                publish = "cargo"

                [[packages]]
                name = "ctl-text"
                path = "crates/text/Cargo.toml"
                publish = "cargo"
            "#}
            .to_owned(),
            format: &TOML,
        },
        "yaml" => InputCase {
            name: "ver.yaml",
            body: indoc! {"
                packages:
                  - name: ctl-core
                    path: crates/core/Cargo.toml
                    publish: cargo
                  - name: ctl-input
                    path: crates/input/Cargo.toml
                    publish: cargo
                  - name: ctl-layout
                    path: crates/layout/Cargo.toml
                    publish: cargo
                  - name: ctl-text
                    path: crates/text/Cargo.toml
                    publish: cargo
            "}
            .to_owned(),
            format: &YAML,
        },
        "jsonc" => InputCase {
            name: "ver.jsonc",
            body: indoc! {r#"
                {
                  // Workspace package declarations
                  "packages": [
                    { "name": "ctl-core", "path": "crates/core/Cargo.toml", "publish": "cargo", },
                    { "name": "ctl-input", "path": "crates/input/Cargo.toml", "publish": "cargo", },
                    { "name": "ctl-layout", "path": "crates/layout/Cargo.toml", "publish": "cargo", },
                    { "name": "ctl-text", "path": "crates/text/Cargo.toml", "publish": "cargo", },
                  ],
                }
            "#}
            .to_owned(),
            format: &JSONC,
        },
        "json" => InputCase {
            name: "ver.json",
            body: indoc! {r#"
                {
                  "packages": [
                    { "name": "ctl-core", "path": "crates/core/Cargo.toml", "publish": "cargo" },
                    { "name": "ctl-input", "path": "crates/input/Cargo.toml", "publish": "cargo" },
                    { "name": "ctl-layout", "path": "crates/layout/Cargo.toml", "publish": "cargo" },
                    { "name": "ctl-text", "path": "crates/text/Cargo.toml", "publish": "cargo" }
                  ]
                }
            "#}
            .to_owned(),
            format: &JSON,
        },
        other => panic!("unknown format {other}"),
    }
}

/// Parses `case` through `ctl_input::Input` into [`SampleConfig`].
///
/// # Panics
///
/// Panics if parsing fails.
#[must_use]
pub fn parse_input_case(case: &InputCase) -> usize {
    let parsed: SampleConfig = Input::new_with_format(case.name, &case.body, case.format)
        .parse()
        .unwrap_or_else(|err| panic!("parse {} failed: {err}", case.name));
    black_box(parsed.packages.len())
}

/// Builds a rich multi-section CLI document with fields and a 20-row table.
#[must_use]
pub fn setup_document() -> Document {
    let mut table = Table::new(["package", "version", "via", "status"]);
    for i in 0..20_usize {
        table = table.row([
            format!("ctl-pkg-{i:02}"),
            format!("0.8.{i}"),
            "cargo (trusted-publishing)".to_owned(),
            if i % 3 == 0 { "published".to_owned() } else { "pending".to_owned() },
        ]);
    }
    let fields = Fields::new()
        .row("repository", "victor-software-house/ctl-core")
        .row("branch", "main")
        .row("enforcement", "merge queue");
    Document::new()
        .heading("ctl-core · release status")
        .fields(fields)
        .section(Section::new("packages", Document::new().table(table)))
}

/// Renders `doc` at `width` columns with ANSI color enabled.
#[must_use]
pub fn render_document(doc: &Document, width: u16) -> usize {
    let rendered = doc.render(RenderOptions::new(ColorMode::Always).width(width));
    black_box(rendered.len())
}

/// Builds a mixed ASCII, CJK, and emoji paragraph for `ctl-text` benchmarks.
#[must_use]
pub fn setup_unicode_text() -> Text {
    let sample = indoc! {"
        Release verification completed for ctl-core 0.8.0 across crates/core, crates/input,
        crates/layout, crates/term, and crates/text. 日本語テスト and emoji width checks stay
        exact when wrapped to narrow terminal viewports without breaking URLs or spans.
    "};
    Text::plain(sample)
}

/// Measures and wraps `text` at `width` terminal cells.
#[must_use]
pub fn layout_unicode_text(text: &Text, width: u16) -> usize {
    let lines = text.render(&Context::new(width));
    let cells: usize = lines
        .iter()
        .map(|line| usize::from(text_width(&line.to_string())))
        .sum();
    black_box(cells)
}
