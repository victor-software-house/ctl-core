//! Callgrind instruction and cache benchmarks for `ctl-core`.

use std::hint::black_box;

use ctl_core::prelude::Document;
use ctl_core_bench::{
    InputCase, layout_unicode_text, parse_input_case, render_document, render_layout_table,
    setup_compact_adversarial_table, setup_compact_help_table, setup_compact_mixed_table,
    setup_document, setup_input_case, setup_unicode_text,
};
use ctl_layout::Table;
use ctl_text::Text;
use gungraun::{library_benchmark, library_benchmark_group, main};

fn drop_input(result: (InputCase, usize)) {
    drop(black_box(result));
}

fn drop_doc(result: (Document, usize)) {
    drop(black_box(result));
}

fn drop_text(result: (Text, usize)) {
    drop(black_box(result));
}

fn drop_table(result: (Table, usize)) {
    drop(black_box(result));
}

fn setup_wide_table() -> Table {
    setup_compact_mixed_table(200, 8)
}

fn setup_huge_table() -> Table {
    setup_compact_mixed_table(2_000, 10)
}

fn setup_adversarial_table() -> Table {
    setup_compact_adversarial_table(512, 12)
}

#[library_benchmark(setup = setup_input_case, teardown = drop_input)]
#[bench::toml("toml")]
#[bench::yaml("yaml")]
#[bench::jsonc("jsonc")]
#[bench::json("json")]
fn input_parse(case: InputCase) -> (InputCase, usize) {
    let count = black_box(parse_input_case(black_box(&case)));
    (case, count)
}

#[library_benchmark(setup = setup_document, teardown = drop_doc)]
fn document_render_w80(doc: Document) -> (Document, usize) {
    let len = black_box(render_document(black_box(&doc), 80));
    (doc, len)
}

#[library_benchmark(setup = setup_document, teardown = drop_doc)]
fn document_render_w40(doc: Document) -> (Document, usize) {
    let len = black_box(render_document(black_box(&doc), 40));
    (doc, len)
}

#[library_benchmark(setup = setup_unicode_text, teardown = drop_text)]
fn text_wrap_w40(text: Text) -> (Text, usize) {
    let cells = black_box(layout_unicode_text(black_box(&text), 40));
    (text, cells)
}

#[library_benchmark(setup = setup_compact_help_table, teardown = drop_table)]
fn compact_help_w80(table: Table) -> (Table, usize) {
    let lines = black_box(render_layout_table(black_box(&table), 80));
    (table, lines)
}

#[library_benchmark(setup = setup_wide_table, teardown = drop_table)]
fn compact_wide_8x200_w120(table: Table) -> (Table, usize) {
    let lines = black_box(render_layout_table(black_box(&table), 120));
    (table, lines)
}

#[library_benchmark(setup = setup_huge_table, teardown = drop_table)]
fn compact_huge_10x2000_w140(table: Table) -> (Table, usize) {
    let lines = black_box(render_layout_table(black_box(&table), 140));
    (table, lines)
}

#[library_benchmark(setup = setup_adversarial_table, teardown = drop_table)]
fn compact_adversarial_12x512_w220(table: Table) -> (Table, usize) {
    let lines = black_box(render_layout_table(black_box(&table), 220));
    (table, lines)
}

library_benchmark_group!(name = ctl_input_parse, benchmarks = input_parse);
library_benchmark_group!(
    name = ctl_render,
    benchmarks = [document_render_w80, document_render_w40, text_wrap_w40]
);
library_benchmark_group!(
    name = ctl_table_compact,
    benchmarks = [
        compact_help_w80,
        compact_wide_8x200_w120,
        compact_huge_10x2000_w140,
        compact_adversarial_12x512_w220,
    ]
);

main!(library_benchmark_groups = [ctl_input_parse, ctl_render, ctl_table_compact]);
