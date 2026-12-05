//! Valgrind DHAT heap benchmarks for `ctl-core`.

use std::hint::black_box;

use ctl_core::prelude::Document;
use ctl_core_bench::{
    InputCase, parse_input_case, render_document, setup_document, setup_input_case,
};
use gungraun::{LibraryBenchmarkConfig, Tool, library_benchmark, library_benchmark_group, main};

fn drop_input(result: (InputCase, usize)) {
    drop(black_box(result));
}

fn drop_doc(result: (Document, usize)) {
    drop(black_box(result));
}

#[library_benchmark(setup = setup_input_case, teardown = drop_input)]
#[bench::toml("toml")]
#[bench::jsonc("jsonc")]
fn input_heap(case: InputCase) -> (InputCase, usize) {
    let count = black_box(parse_input_case(black_box(&case)));
    (case, count)
}

#[library_benchmark(setup = setup_document, teardown = drop_doc)]
fn render_w80_heap(doc: Document) -> (Document, usize) {
    let len = black_box(render_document(black_box(&doc), 80));
    (doc, len)
}

library_benchmark_group!(name = ctl_dhat, benchmarks = [input_heap, render_w80_heap]);

main!(
    config = LibraryBenchmarkConfig::default().default_tool(Tool::DHAT),
    library_benchmark_groups = ctl_dhat
);
