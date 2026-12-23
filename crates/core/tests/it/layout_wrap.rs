//! Public semantic layout contract.
use ctl_core::{ColorMode, Column, Document, RenderOptions, Table, formatdoc};

#[test]
fn paragraph_wraps_to_explicit_width() {
    let text = "one two three four five six seven eight";
    let rendered = Document::new()
        .paragraph(text)
        .render(RenderOptions::new(ColorMode::Never).width(16));
    assert!(rendered.lines().count() > 1, "{rendered:?}");
    assert!(rendered.ends_with('\n'), "{rendered:?}");
}

#[test]
fn narrow_table_stacks_labels_and_description() {
    let table = Table::headless([Column::untitled(), Column::untitled(), Column::untitled()])
        .stacked_below(64, 2)
        .row(("-f", "--format", "Output representation"));
    let rendered = Document::new()
        .table(table)
        .render(RenderOptions::new(ColorMode::Never).width(40));
    let indent = "  ";
    assert_eq!(
        rendered,
        formatdoc! {"
            {indent}-f --format
            {indent}  Output representation
        "}
    );
}
