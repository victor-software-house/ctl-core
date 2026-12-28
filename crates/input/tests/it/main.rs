//! The located tree, the format trait and the registry, through the public API.
#![expect(
    clippy::panic,
    reason = "integration test helpers panic on unexpected test inputs or states"
)]

mod common;
mod de_faults;
mod de_keyed;
mod de_scalars;
mod de_shapes;
mod de_tagged;
mod fixtures;
mod input_json;
mod input_tree;
mod json_grammar;
mod json_suite;
mod jsonc;
mod messages;
mod refusals;
mod registry;
mod resolve_json;
mod resolve_toml;
mod resolve_yaml;
mod source_context;
mod tree_json;
mod tree_toml;
mod tree_yaml;
