//! Configurable table width balance, per-column width shares, and wrapped
//! body cell line limits through `Table`, `RenderOptions`, and environment
//! variables.

use std::{
    io::{self, Write as _},
    num::NonZeroU16,
};

use ctl_core::prelude::*;

use crate::common::child::{self, Scope};

const CHILD: Scope = Scope::new("CTL_CORE_TABLE_LAYOUT_CHILD", "table_layout");

#[expect(
    clippy::expect_used,
    reason = "test helper constructs non-zero column shares and line caps"
)]
fn nz(value: u16) -> NonZeroU16 {
    NonZeroU16::new(value).expect("non-zero test value")
}

fn base_options() -> RenderOptions {
    RenderOptions::new(ColorMode::Never)
        .frame(Frame::Plain)
        .record_style(RecordStyle::KeysRight)
        .row_separation(RowSeparation::None)
        .column_floor(4)
        .table_fit(TableFit::Wrap)
        .table_balance(WidthBalance::WidestFirst)
        .max_cell_lines(None)
}

fn render(table: impl Into<Table>, width: u16, options: &RenderOptions) -> String {
    Document::new()
        .table(table)
        .render(options.width(width).fallback_width(None))
}

#[test]
fn proportional_balance_gives_wide_column_more_room_than_widest_first() {
    let table = Table::new(["mid", "long"]).row([
        "word1 word2 word3 word4",
        "alpha1 alpha2 alpha3 alpha4 alpha5 alpha6 alpha7 alpha8",
    ]);
    let widest = render(table.clone(), 40, &base_options());
    let prop = render(
        table,
        40,
        &base_options().table_balance(WidthBalance::Proportional),
    );
    let widest_header = widest.lines().next().expect("widest header");
    let prop_header = prop.lines().next().expect("prop header");
    assert!(
        prop_header.find("long").expect("prop long")
            < widest_header.find("long").expect("widest long"),
        "proportional should trim mid so long gets more space: widest={widest:?} prop={prop:?}"
    );
}

#[test]
fn column_shares_on_table_override_render_options() {
    static OPT_SHARES: [NonZeroU16; 2] = [NonZeroU16::new(3).unwrap(), NonZeroU16::new(1).unwrap()];

    let base = Table::new(["left", "right"]).row((
        "alpha beta gamma delta epsilon",
        "one two three four five six seven eight nine ten",
    ));
    let from_options = render(base.build(), 42, &base_options().column_shares(&OPT_SHARES));
    let from_table = render(
        Table::new([
            Column::text("left").share(nz(1)),
            Column::text("right").share(nz(2)).share(nz(3)),
        ])
        .row((
            "alpha beta gamma delta epsilon",
            "one two three four five six seven eight nine ten",
        ))
        .build(),
        42,
        &base_options().column_shares(&OPT_SHARES),
    );
    let opt_pos = from_options
        .lines()
        .next()
        .expect("opt header")
        .find("right")
        .expect("right header");
    let table_pos = from_table
        .lines()
        .next()
        .expect("table header")
        .find("right")
        .expect("right header");
    assert!(
        table_pos < opt_pos,
        "table column_share (1:3) must override options (3:1): options={from_options:?} table={from_table:?}"
    );
    assert_eq!(table_pos, 12, "1:3 share at 40 content cells: {from_table}");
}

#[test]
fn max_cell_lines_defaults_to_full_wrap_and_table_can_override_options() {
    let table = Table::new(["k", "description"])
        .row(["id", "one two three four five six seven eight nine ten"]);
    let unlimited = render(table.clone(), 16, &base_options());
    assert!(
        unlimited.lines().count() > 4,
        "default wraps all lines without cutting: {unlimited}"
    );
    assert!(!unlimited.contains('…'), "default never cuts: {unlimited}");

    let capped = render(
        table.clone(),
        16,
        &base_options().max_cell_lines(Some(nz(2))),
    );
    assert_eq!(
        capped.lines().collect::<Vec<_>>(),
        ["k   description", "id  one two", "    three four…"]
    );

    let table_uncapped = render(
        table.clone().max_cell_lines(None),
        16,
        &base_options().max_cell_lines(Some(nz(2))),
    );
    assert_eq!(table_uncapped, unlimited);

    let table_one_line = render(table.max_cell_lines(Some(nz(1))), 16, &base_options());
    assert_eq!(
        table_one_line.lines().collect::<Vec<_>>(),
        ["k   description", "id  one two…"]
    );
}

#[expect(
    clippy::expect_used,
    reason = "child test helper panics on stdout write failure"
)]
fn written(document: &str) {
    io::stdout()
        .write_all(document.as_bytes())
        .expect("write the child's output");
}

fn open() -> RenderOptions {
    RenderOptions::new(ColorMode::Never)
        .frame(Frame::Plain)
        .record_style(RecordStyle::KeysRight)
        .row_separation(RowSeparation::None)
        .column_floor(4)
        .table_fit(TableFit::Wrap)
}

#[test]
fn environment_configures_balance_shares_and_max_cell_lines() {
    let Some(output) = child::in_child(
        CHILD,
        "environment_configures_balance_shares_and_max_cell_lines",
        &[
            ("CTL_CORE_TABLE_BALANCE", "proportional"),
            ("CTL_CORE_COLUMN_SHARES", "1,3"),
            ("CTL_CORE_MAX_CELL_LINES", "2"),
        ],
    ) else {
        child::case(|| {
            let options = open();
            assert_eq!(options.resolved_table_balance(), WidthBalance::Proportional);
            assert_eq!(options.resolved_column_shares(), vec![nz(1), nz(3)]);
            assert_eq!(options.resolved_max_cell_lines(), Some(nz(2)));
            let table = Table::new(["k", "description"])
                .row(["id", "one two three four five six seven eight nine ten"]);
            written(&render(table, 16, &options));
        });
        return;
    };
    let rendered = child::case_stdout(&output);
    assert_eq!(
        rendered.lines().collect::<Vec<_>>(),
        ["k   description", "id  one two", "    three four…"]
    );
}

#[test]
fn environment_max_cell_lines_zero_disables_cap() {
    let Some(output) = child::in_child(
        CHILD,
        "environment_max_cell_lines_zero_disables_cap",
        &[("CTL_CORE_MAX_CELL_LINES", "0")],
    ) else {
        child::case(|| {
            let options = open();
            assert_eq!(options.resolved_max_cell_lines(), None);
            let table = Table::new(["k", "description"])
                .row(["id", "one two three four five six seven eight nine ten"]);
            written(&render(table, 16, &options));
        });
        return;
    };
    let rendered = child::case_stdout(&output);
    assert!(!rendered.contains('…'), "0 turns cap off: {rendered}");
    assert!(rendered.lines().count() > 4, "full wrap kept: {rendered}");
}
