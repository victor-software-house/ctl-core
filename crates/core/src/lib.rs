//! A framework for command-line programs built on clap. A library, not a
//! command.
//!
//! A program declares its arguments with clap's derive macros and writes a
//! handler that returns a typed result. ctl-core parses the arguments, prints
//! help, and writes the result as terminal text or as JSON. It also supplies
//! the shared flags, colour policy, error output, and exit codes. One
//! serializable result feeds the pretty, colourless, and JSON output.
//!
//! ## Quick start
//!
//! The derive macros expand to paths in `clap` and `serde`, so a program
//! depends on both itself, each with its `derive` feature:
//!
//! ```text
//! cargo add ctl-core
//! cargo add clap --no-default-features --features std,derive
//! cargo add serde --features derive
//! ```
//!
//! ```no_run
//! use ctl_core::prelude::*;
//! use serde::Serialize;
//!
//! #[derive(Parser)]
//! #[command(version, about = "example")]
//! struct Cli {
//!     #[command(flatten)]
//!     output: OutputArgs,
//!     #[command(subcommand)]
//!     command: Command,
//! }
//!
//! #[derive(Subcommand)]
//! enum Command {
//!     /// Show status.
//!     Status,
//! }
//!
//! #[derive(Serialize)]
//! struct Status {
//!     pending: usize,
//! }
//!
//! impl Present for Status {
//!     fn present(&self) -> Document {
//!         Document::new().fields(Fields::new().row("pending", self.pending.to_string()))
//!     }
//! }
//!
//! fn main() -> ExitCode {
//!     App::<Cli>::new("example")
//!         .view(|cli| cli.output.view())
//!         .run(|cli| match cli.command {
//!             Command::Status => Ok(Status { pending: 0 }),
//!         })
//! }
//! ```
//!
//! The default `app` feature covers this example.
//!
//! ## Where to start
//!
//! - [`App`] runs a CLI: it parses argv, calls your handler, and writes the
//!   result or the error. [`prelude`] is the one ctl-core import a binary
//!   needs.
//! - [`Present`] maps a serializable result to a [`Document`], and its
//!   [`Outcome`] says whether the result succeeded. [`View`] writes it through
//!   a [`Format`]: `pretty` text, colourless text, or `json`, or a format the
//!   CLI registers on [`Formats`].
//! - [`Document`] builds human output from headings, paragraphs, [`Fields`],
//!   [`Table`]s, [`Section`]s, and [`Notice`]s. It has no layout in it.
//! - [`OutputArgs`], [`DryRunArgs`], and [`EnvPrefix`] are the shared flags and
//!   the environment binding. [`ColorMode`] and [`FormatName`] are the values
//!   the flags parse to. A [`FlagWarning`] reports a [`FlagClash`] between two
//!   of them, where the last one given wins.
//! - [`RenderOptions`] and [`Theme`] set how a document renders: the width
//!   policy, the record and table framing, and the style of each role.
//! - [`Envelope`] and [`ErrorBody`] are the JSON error shape, with a field for
//!   each part of a failure. A handler returns a [`CommandError`] to give a
//!   failure its own exit code and a `kind` value a script can match on.
//! - [`input::Input`], from the `ctl-input` crate, loads a CLI's declared
//!   config from YAML or TOML, and reports every problem on its file and line.
//!   [`input::FieldPath`] and [`input::Input::place`] place a problem of the
//!   CLI's own the same way.
//! - [`cache::Cache`] provides bounded, TTL/TTI-aware in-memory caching with
//!   explicit invalidation and an injectable [`cache::Clock`], decoupled from
//!   environment-variable resolution.
//!
//! ## How output flows
//!
//! ```text
//! Clap types ──→ App ──→ typed domain result ──→ Format ──┬──→ data ──→ JSON
//!                                                          └──→ Document ──→ pretty
//! ```
//!
//! - Domain handlers return data. They do not print, read terminal state, or
//!   choose the output format.
//! - [`Present`] maps a serializable result to a semantic [`Document`].
//! - [`View`] hands the result to its [`Format`], which serializes it or
//!   renders its document. `pretty`, `json`, `tsv`, `csv`, and `markdown` are
//!   such formats, and a CLI adds its own on [`Formats`]. With no format named,
//!   a terminal gets `pretty` and a pipe gets `tsv`.
//! - Success goes to stdout and failure to stderr, in JSON as in pretty output.
//!   A machine format, such as JSON, never contains ANSI.
//! - A reader that closes stdout early, such as `head -1`, does not change the
//!   exit code. A command that succeeded exits 0, and a failure keeps its code.
//!   [`App::broken_pipe`] can make every closed pipe a failure.
//!
//! [`prelude`] is the one ctl-core import a program's `main.rs` needs.
//!
//! ## The rendering engine
//!
//! A [`Document`] renders through three companion crates, which a CLI can also
//! use directly through the re-exports [`mod@text`], [`layout`], and
//! [`term`] (`term` with `view` or `help`):
//!
//! - `ctl-text`: styled spans, lines, and text, with widths counted in terminal
//!   cells, wrapping, and truncation. Text from outside the program loses its
//!   control characters when a span is built.
//! - `ctl-layout`: the widgets a document becomes, such as tables, records, and
//!   rules. They lay out plain lines of styled spans and never see an escape
//!   sequence.
//! - `ctl-term`: whether to write colour and how wide to lay out, decided for
//!   the stream being written. Its `Encoder` is the one place an escape
//!   sequence is written, hyperlinks included.
//!
//! A [`Theme`] maps each [`Role`] to a style on the way from the document to
//! the widgets. [`document::Text`] holds roles and [`text::Text`] holds
//! styles.
//!
//! ## Cargo features
//!
//! Features are additive. Unused ones do not compile `clap`, `schemars`, or
//! the rendering crates. `document` builds documents with no layout or
//! terminal engine; it takes `ctl-text` for the `Link` a span can point to.
//! `render` adds `ctl-layout` and `ctl-term`'s encoder, and
//! renders to a `String` without reading any terminal. `help` and `view` turn
//! on `ctl-term`'s `detect` feature, which reads the stream's width and
//! decides colour for it.
//!
//! Declared input lives in the `ctl-input` crate, re-exported as `input`, and
//! takes one feature per format. `input-toml` reads TOML, `input-yaml` reads
//! YAML, `input-jsonc` reads JSONC with comments and trailing commas, and
//! `input-json` reads strict JSON; none links another's parser. `validate` adds
//! garde validation, and `input` enables all four formats with `validate`.
//!
//! With `input-document` and an input format, `App` adds `--input <FILE>` and
//! `--input-format <NAME>` to every command, so a run is filled from a TOML,
//! YAML, JSONC or JSON document, and `App::without_input` removes them.
//! [`App::input_schema`] returns the JSON Schema for the keys a command accepts
//! in that document. `input-document` turns on `app` and `error-context`,
//! which places a bad document value on its key.
//!
//! [`App::catalog`] builds a single-source [`catalog::CommandCatalog`] from
//! the Clap command tree and optional [`catalog::CommandMeta`]. Opt-in
//! `describe`, `skill`, and `man` features serve `<cli> describe [path...]`,
//! progressive three-tier `<cli> skill [topic]
//! [--stub|--frontmatter|--full|--topics]`, and `<cli> man [path...]` from that
//! catalog, opt-in `mcp` builds a transport-agnostic [`mcp::McpServer`]
//! executing tools and read-only resources (including `skill` and
//! `skill/<topic>`) in-process, and opt-in `mcp-unixd` adds single-daemon Unix
//! socket transport ([`mcp::unixd`]) and built-in `<cli> mcp` dispatch via
//! [`App::run_mcp`].
//!
//! `App` also provides zero-dependency typo suggestions across subcommands
//! (including active built-in verbs), long flags, and enumerated values without
//! enabling Clap's `suggestions` feature (`App::without_suggestions`), a
//! dedicated [`help::AgentHelp`] footer apart from `Examples`
//! (`App::agent_help`, `App::without_agent_help`), and zero-subprocess agent
//! environment detection ([`agent`], [`AgentMode`]) that appends targeted
//! command help to stderr on non-machine exit-2 usage errors.
//!
//! Opt-in `live` exposes cursor-managed live redraw regions and rail note
//! cards without raw keyboard input. Opt-in `prompt-core`, `prompt-select`,
//! `prompt-input`, `prompt-form`, and umbrella `prompt` build interactive
//! rail prompts and multi-step forms on top of `Theme`, `Document`, `NoteBox`,
//! and `LiveRegion`.
#![cfg_attr(
    not(feature = "agent"),
    doc = "",
    doc = "[`agent`]: crate#cargo-features",
    doc = "[`AgentMode`]: crate#cargo-features"
)]
#![cfg_attr(
    not(feature = "app"),
    doc = "",
    doc = "[`App`]: crate#cargo-features",
    doc = "[`App::broken_pipe`]: crate#cargo-features",
    doc = "[`App::catalog`]: crate#cargo-features",
    doc = "[`catalog::CommandCatalog`]: crate#cargo-features",
    doc = "[`catalog::CommandMeta`]: crate#cargo-features",
    doc = "[`CommandError`]: crate#cargo-features"
)]
#![cfg_attr(
    not(feature = "help"),
    doc = "",
    doc = "[`help::AgentHelp`]: crate#cargo-features"
)]
#![cfg_attr(
    not(feature = "mcp"),
    doc = "",
    doc = "[`mcp::McpServer`]: crate#cargo-features"
)]
#![cfg_attr(
    not(feature = "mcp-unixd"),
    doc = "",
    doc = "[`mcp::unixd`]: crate#cargo-features",
    doc = "[`App::run_mcp`]: crate#cargo-features"
)]
#![cfg_attr(
    not(feature = "input-document"),
    doc = "",
    doc = "[`App::input_schema`]: crate#cargo-features"
)]
#![cfg_attr(
    not(feature = "view"),
    doc = "",
    doc = "[`Present`]: crate#cargo-features",
    doc = "[`Outcome`]: crate#cargo-features",
    doc = "[`View`]: crate#cargo-features"
)]
#![cfg_attr(
    not(feature = "document"),
    doc = "",
    doc = "[`Document`]: crate#cargo-features",
    doc = "[`Fields`]: crate#cargo-features",
    doc = "[`Table`]: crate#cargo-features",
    doc = "[`Section`]: crate#cargo-features",
    doc = "[`Notice`]: crate#cargo-features",
    doc = "[`Role`]: crate#cargo-features",
    doc = "[`document::Text`]: crate#cargo-features"
)]
#![cfg_attr(
    not(feature = "view"),
    doc = "",
    doc = "[`Format`]: crate#cargo-features",
    doc = "[`Formats`]: crate#cargo-features"
)]
#![cfg_attr(
    not(feature = "cli"),
    doc = "",
    doc = "[`OutputArgs`]: crate#cargo-features",
    doc = "[`DryRunArgs`]: crate#cargo-features",
    doc = "[`EnvPrefix`]: crate#cargo-features",
    doc = "[`FlagWarning`]: crate#cargo-features",
    doc = "[`FlagClash`]: crate#cargo-features"
)]
#![cfg_attr(
    not(feature = "render"),
    doc = "",
    doc = "[`RenderOptions`]: crate#cargo-features",
    doc = "[`Theme`]: crate#cargo-features",
    doc = "[`layout`]: crate#cargo-features",
    doc = "[`text::Text`]: crate#cargo-features"
)]
#![cfg_attr(
    not(any(feature = "view", feature = "help", feature = "live")),
    doc = "",
    doc = "[`term`]: crate#cargo-features"
)]
#![cfg_attr(
    not(any(
        feature = "input-yaml",
        feature = "input-json",
        feature = "input-jsonc",
        feature = "input-toml"
    )),
    doc = "",
    doc = "[`input::Input`]: crate#cargo-features",
    doc = "[`input::FieldPath`]: crate#cargo-features",
    doc = "[`input::Input::place`]: crate#cargo-features"
)]
// ast-grep-ignore: no-stuttering-call -- inner attribute cannot follow a use import
#![doc = document_features::document_features!()]
#![cfg_attr(docsrs, feature(doc_cfg))]

#[cfg(all(
    feature = "input-document",
    not(any(
        feature = "input-yaml",
        feature = "input-json",
        feature = "input-jsonc",
        feature = "input-toml"
    ))
))]
compile_error!(
    "ctl-core's `input-document` feature reads a document through an input format: also turn on `input-toml`, `input-yaml`, `input-jsonc`, `input-json` or `input`"
);

#[cfg(any(feature = "skill", test))]
extern crate self as ctl_core;

#[cfg(feature = "app")]
pub mod app;
pub mod cache;
#[cfg(feature = "diagnostics")]
pub mod diagnostic;
#[cfg(feature = "app")]
pub use app::catalog;
#[cfg(feature = "mcp")]
pub use app::mcp;
#[cfg(feature = "agent")]
pub use ctl_agents as agent;
#[cfg(feature = "shell-init")]
mod assets;
#[cfg(feature = "cli")]
mod cli;
mod integrations;
mod output;
pub mod prelude;

#[cfg(feature = "input-document")]
#[doc(hidden)]
pub use app::InputConflicts;
#[cfg(feature = "app")]
#[doc(hidden)]
pub use app::{App, BrokenPipe, CommandError, MissingArgContext};
#[cfg(feature = "completion")]
pub use cli::completion;
#[cfg(feature = "cli")]
pub use cli::flags;
#[cfg(feature = "help")]
pub use cli::help;
#[cfg(feature = "help")]
#[doc(hidden)]
pub use cli::help::{AgentHelp, AgentHelpPlacement, HelpExamples};
#[cfg(feature = "man")]
pub use cli::man;
#[cfg(feature = "cli")]
pub use cli::parser;
#[cfg(feature = "shell")]
pub use cli::shell;
#[cfg(feature = "shell-init")]
pub use cli::shell_init;
#[cfg(feature = "usage")]
pub use cli::usage;
#[doc(hidden)]
pub use color::ColorMode;
#[cfg(feature = "agent")]
#[doc(hidden)]
pub use ctl_agents::{Agent, AgentDetection, AgentMode, TerminalAttachment};
#[cfg(feature = "fixture")]
pub use ctl_fixture as fixture;
#[cfg(feature = "forge")]
pub use ctl_forge as forge;
#[cfg(feature = "git")]
pub use ctl_git as git;
#[cfg(any(
    feature = "input-yaml",
    feature = "input-json",
    feature = "input-jsonc",
    feature = "input-toml"
))]
pub use ctl_input as input;
#[cfg(feature = "render")]
pub use ctl_layout as layout;
#[cfg(feature = "document")]
pub use ctl_macros::{doc, text};
#[cfg(feature = "skill")]
pub use ctl_macros::{skill, topic};
#[cfg(any(feature = "view", feature = "help", feature = "live"))]
pub use ctl_term as term;
pub use ctl_text as text;
#[cfg(feature = "unsafe-chars")]
pub use ctl_text::unsafe_chars;
#[cfg(all(feature = "diagnostics", feature = "app"))]
#[doc(hidden)]
pub use diagnostic::DiagnosticError;
#[cfg(feature = "diagnostics")]
#[doc(hidden)]
pub use diagnostic::{
    DefaultDiagnosticFormatter, Diagnostic, DiagnosticConfigError, DiagnosticDecor,
    DiagnosticFormatter, DiagnosticRenderConfig, DiagnosticStyle, HyperlinkSetting, IntoDiagnostic,
    LabeledSpan, SecretFieldMatcher, Severity, SourceText, SpanRole, SpanVisibility,
    render_diagnostic,
};
#[cfg(feature = "document")]
#[doc(hidden)]
pub use document::Document;
#[cfg(feature = "document")]
pub use document::IntoSpans;
#[cfg(feature = "document")]
#[doc(hidden)]
pub use document::dsl as __dsl;
#[cfg(feature = "document")]
#[doc(hidden)]
pub use document::{
    Block, CellLineLimit, CodeBlock, Column, DEFAULT_SPAN_SEPARATOR, Fields, IntoRow, List,
    ListEntry, ListMarker, Notice, NoticeLevel, Role, Rule, Section, Span, Stacked, Table,
    TableBuilder, TableFit, Text,
};
#[cfg(feature = "cli")]
#[doc(hidden)]
pub use flags::EnvPrefix;
#[cfg(feature = "cli")]
#[doc(hidden)]
pub use flags::{
    ColorLong, DryRunArgs, FlagClash, FlagWarning, FormatArgs, FormatLong, OutputArgs,
    chassis_warnings, emit_warnings, resolve_color, switch, warn_opposites,
};
#[doc(hidden)]
pub use format::FormatName;
#[cfg(feature = "view")]
#[doc(hidden)]
pub use format::{Format, Formats};
#[cfg(feature = "document")]
#[doc(hidden)]
pub use format::{MarkdownOptions, MarkdownTableStyle};
#[doc(hidden)]
pub use indoc::{concatdoc, eprintdoc, formatdoc, indoc, printdoc, writedoc};
pub use integrations::github_actions;
#[cfg(feature = "schema")]
pub use integrations::schema;
#[cfg(feature = "validate")]
pub use integrations::validate;
#[doc(hidden)]
pub use model::{Envelope, ErrorBody, SCHEMA_VERSION, Suggestion};
#[cfg(feature = "document")]
pub use output::document;
#[cfg(feature = "render")]
pub use output::render;
#[cfg(feature = "prompt-core")]
pub use output::render::prompt;
#[cfg(feature = "render")]
pub(crate) use output::render::theme;
#[cfg(feature = "view")]
pub use output::view;
pub use output::{color, format, model};
#[cfg(any(feature = "view", feature = "help"))]
#[doc(hidden)]
pub use render::{
    DEFAULT_COLUMN_BUFFER, DEFAULT_COLUMN_BUFFER_ENV, DEFAULT_COLUMN_BUFFER_ENVS,
    DEFAULT_MINIMUM_AUTOMATIC_WIDTH,
};
#[cfg(feature = "render")]
#[doc(hidden)]
pub use render::{
    DEFAULT_COLUMN_FLOOR_ENV, DEFAULT_COLUMN_FLOOR_ENVS, DEFAULT_COLUMN_SHARES_ENV,
    DEFAULT_COLUMN_SHARES_ENVS, DEFAULT_FALLBACK_WIDTH, DEFAULT_LIST_STYLE_ENV,
    DEFAULT_LIST_STYLE_ENVS, DEFAULT_MAX_CELL_LINES_ENV, DEFAULT_MAX_CELL_LINES_ENVS,
    DEFAULT_RECORD_STYLE_ENV, DEFAULT_RECORD_STYLE_ENVS, DEFAULT_ROW_SEPARATION_ENV,
    DEFAULT_ROW_SEPARATION_ENVS, DEFAULT_TABLE_BALANCE_ENV, DEFAULT_TABLE_BALANCE_ENVS,
    DEFAULT_TABLE_FIT_ENV, DEFAULT_TABLE_FIT_ENVS, Frame, RecordStyle, RenderOptions,
    RowSeparation, WidthBalance,
};
#[cfg(feature = "highlight")]
#[doc(hidden)]
pub use render::{DEFAULT_SYNTAX_THEME, DEFAULT_SYNTAX_THEME_ENV, DEFAULT_SYNTAX_THEME_ENVS};
#[cfg(feature = "render")]
pub use theme::Theme;
#[cfg(feature = "usage")]
#[doc(hidden)]
pub use usage::{
    HiddenCommands, SpecOptions, mount_directives, mount_line, spec, spec_bin, spec_with, take,
    take_with,
};
#[cfg(feature = "view")]
#[doc(hidden)]
pub use view::Present;
#[cfg(feature = "view")]
#[doc(hidden)]
pub use view::{
    Captured, DEFAULT_JSON_LAYOUT_ENV, DEFAULT_JSON_LAYOUT_ENVS, Destination, JsonLayout, Outcome,
    View,
};

/// The README's example, compiled as a doctest. It needs the default `app`
/// feature.
#[doc = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/README.md"))]
#[cfg(doctest)]
#[cfg(feature = "app")]
pub struct ReadmeDoctests;
