//! Integration tests for `ctl-core`, linked as one binary.
#![allow(
    missing_docs,
    reason = "an integration test crate has no public API to document"
)]

mod common;

#[cfg(feature = "app")]
mod agent_and_suggestions;
#[cfg(all(feature = "describe", feature = "skill"))]
mod catalog_describe_skill;
#[cfg(feature = "app")]
mod clap_display;
#[cfg(feature = "cli")]
mod cli;
#[cfg(feature = "cli")]
mod color_argv;
#[cfg(all(feature = "completion", feature = "app", feature = "fixture"))]
mod completion;
#[cfg(feature = "diagnostics")]
mod diagnostics;
#[cfg(feature = "cli")]
mod env_flags;
#[cfg(all(feature = "app", not(feature = "error-context")))]
mod error_context_off;
#[cfg(feature = "fixture")]
mod fixture;
#[cfg(feature = "cli")]
mod flag_warnings;
mod format_tokens;
#[cfg(feature = "app")]
mod formats;
#[cfg(all(feature = "app", feature = "fixture"))]
mod github_actions;
#[cfg(feature = "app")]
mod help_sections;
#[cfg(feature = "view")]
mod hyperlinks;
#[cfg(feature = "input")]
mod input;
#[cfg(all(feature = "input", feature = "fixture"))]
mod input_config;
#[cfg(all(feature = "input", feature = "fixture"))]
mod input_discover;
#[cfg(all(
    feature = "input-document",
    feature = "fixture",
    feature = "input-yaml",
    feature = "input-json",
    feature = "input-toml"
))]
mod input_document;
#[cfg(all(
    feature = "app",
    feature = "fixture",
    feature = "input",
    feature = "input-json",
    feature = "input-toml"
))]
mod input_formats;
#[cfg(all(feature = "input-json", feature = "fixture"))]
mod input_json;
#[cfg(all(
    feature = "input-yaml",
    not(feature = "input-json"),
    not(feature = "input-jsonc"),
    not(feature = "input-toml")
))]
mod input_json_off;
#[cfg(all(feature = "input", feature = "fixture"))]
mod input_limits;
#[cfg(feature = "input-document")]
mod input_schema;
#[cfg(all(
    feature = "input",
    feature = "input-json",
    feature = "input-toml",
    feature = "fixture"
))]
mod input_toml;
#[cfg(all(feature = "input-toml", not(feature = "input-yaml")))]
mod input_toml_alone;
#[cfg(feature = "app")]
mod json_failures;
#[cfg(feature = "render")]
mod layout_wrap;
#[cfg(feature = "man")]
mod man_and_pager;
#[cfg(feature = "mcp")]
mod mcp;
#[cfg(feature = "mcp-unixd")]
mod mcp_unixd;
#[cfg(feature = "mcp-unixd")]
mod mcp_unixd_cli;
#[cfg(feature = "app")]
mod missing_suggestions;
#[cfg(all(unix, feature = "usage", feature = "fixture"))]
mod mount_raw;
#[cfg(feature = "help")]
mod parity;
#[cfg(feature = "cli")]
mod parse;
#[cfg(feature = "prompt")]
mod prompt;
#[cfg(feature = "prompt")]
mod prompt_ergonomics;
#[cfg(all(unix, feature = "prompt"))]
mod prompt_pty;
#[cfg(feature = "app")]
mod records;
#[cfg(feature = "schema")]
mod schema_models;
#[cfg(feature = "shell")]
mod shell_detect;
#[cfg(all(feature = "shell-init", feature = "app", feature = "fixture"))]
mod shell_init;
#[cfg(feature = "app")]
mod stderr_and_handle;
#[cfg(feature = "render")]
mod style_ansi;
#[cfg(feature = "app")]
mod table_fit;
#[cfg(feature = "app")]
mod table_layout;
#[cfg(feature = "app")]
mod tabular;
#[cfg(feature = "usage")]
mod usage_spec;
#[cfg(feature = "view")]
mod view;
#[cfg(all(unix, feature = "app"))]
mod width;
