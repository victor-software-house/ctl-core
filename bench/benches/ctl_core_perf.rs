//! Callgrind instruction and cache benchmarks for `ctl-core`.

use std::hint::black_box;

use ctl_core::prelude::Document;
use ctl_core_bench::{
    InputCase, layout_unicode_text, parse_input_case, render_document, setup_document,
    setup_input_case, setup_unicode_text,
};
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

library_benchmark_group!(name = ctl_input_parse, benchmarks = input_parse);
library_benchmark_group!(
    name = ctl_render,
    benchmarks = [document_render_w80, document_render_w40, text_wrap_w40]
);

main!(library_benchmark_groups = [ctl_input_parse, ctl_render]);
