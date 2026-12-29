//! One import for a program's `main.rs`.
//!
//! The prelude re-exports what a binary needs:
//!
//! - [`App`] with `app`, and the [`Present`] trait with `view`;
//! - the document builders and the shared flags;
//! - the render and view options, and the `indoc` macros;
//! - clap's `Parser`, `Args`, and `Subcommand` traits, and [`ExitCode`].
//!
//! Each group needs the feature that builds it, so a narrow feature set gets a
//! smaller prelude.
//!
//! The prelude does not bring clap's derive macros along. They expand to
//! `clap::` paths, and `#[derive(Serialize)]` to `serde::` paths, so a program
//! depends on `clap` and `serde` itself, each with its `derive` feature, as the
//! [crate quick start](crate#quick-start) shows.
//!
//! ```no_run
//! use ctl_core::prelude::*;
//! use serde::Serialize;
//!
//! #[derive(Parser)]
//! #[command(version, about = "toy")]
//! struct Cli {
//!     #[command(flatten)]
//!     output: OutputArgs,
//! }
//!
//! #[derive(Serialize)]
//! struct Done;
//!
//! impl Present for Done {
//!     fn present(&self) -> Document {
//!         Document::new().paragraph("done")
//!     }
//! }
//!
//! fn main() -> ExitCode {
//!     App::<Cli>::new("toy")
//!         .view(|cli| cli.output.view())
//!         .run(|_| Ok(Done))
//! }
//! ```
#![cfg_attr(not(feature = "app"), doc = "", doc = "[`App`]: crate#cargo-features")]
#![cfg_attr(
    not(feature = "view"),
    doc = "",
    doc = "[`Present`]: crate#cargo-features"
)]

#[doc(no_inline)]
pub use std::process::ExitCode;

#[cfg(feature = "cli")]
#[doc(no_inline)]
pub use clap::{Args, Parser, Subcommand};
#[cfg(feature = "agent")]
pub use ctl_agents::{Agent, AgentDetection, AgentMode, TerminalAttachment};
#[doc(no_inline)]
pub use indoc::{concatdoc, eprintdoc, formatdoc, indoc, printdoc, writedoc};

#[cfg(feature = "input-document")]
pub use crate::app::InputConflicts;
#[cfg(feature = "app")]
pub use crate::app::{App, BrokenPipe, CommandError, MissingArgContext};
#[cfg(feature = "skill")]
pub use crate::catalog::skill::{
    BudgetFormula, DescriptionSource, ExampleRequirement, FrontmatterError, SkillBudget,
    SkillCheckError, SkillCheckPolicy, SkillDescription, SkillDoc, SkillDocBuilder,
    SkillFrontmatter, SkillName, SkillPart, SkillReference, SkillSentinel, SkillTopic,
    SkillTopicBuilder, SkillViolation, StubConfig, TopicSlug,
};
#[cfg(feature = "app")]
pub use crate::catalog::{
    CommandCatalog, ExamplesLayout, SurfaceCase, SurfaceCrawl, SurfaceCrawlBuilder, SurfaceGroup,
    SurfaceToggle,
};
#[cfg(feature = "diagnostics")]
pub use crate::diagnostic::{
    DefaultDiagnosticFormatter, Diagnostic, DiagnosticFormatter, DiagnosticRenderConfig,
    DiagnosticStyle, IntoDiagnostic, LabeledSpan, SecretFieldMatcher, Severity, SourceText,
    SpanRole, SpanVisibility,
};
#[cfg(feature = "document")]
pub use crate::document::{
    CellLineLimit, CodeBlock, Column, DEFAULT_SPAN_SEPARATOR, Document, Fields, IntoRow, IntoSpans,
    List, ListEntry, ListMarker, Notice, NoticeLevel, Role, Rule, Section, Span, Stacked, Table,
    TableBuilder, TableFit, Text, doc, text,
};
#[cfg(feature = "cli")]
pub use crate::flags::{
    ColorLong, DryRunArgs, EnvPrefix, FormatArgs, FormatLong, OutputArgs, chassis_warnings,
    emit_warnings, warn_opposites,
};
#[cfg(feature = "view")]
pub use crate::format::{Format, Formats};
#[cfg(feature = "document")]
pub use crate::format::{MarkdownOptions, MarkdownTableStyle};
#[cfg(feature = "help")]
pub use crate::help::{AgentHelp, AgentHelpPlacement, HelpExamples};
#[cfg(feature = "cli")]
pub use crate::parser::verify;
#[cfg(any(feature = "view", feature = "help"))]
pub use crate::render::{
    DEFAULT_COLUMN_BUFFER, DEFAULT_COLUMN_BUFFER_ENV, DEFAULT_COLUMN_BUFFER_ENVS,
    DEFAULT_MINIMUM_AUTOMATIC_WIDTH,
};
#[cfg(feature = "render")]
pub use crate::render::{
    DEFAULT_COLUMN_FLOOR_ENV, DEFAULT_COLUMN_FLOOR_ENVS, DEFAULT_COLUMN_SHARES_ENV,
    DEFAULT_COLUMN_SHARES_ENVS, DEFAULT_FALLBACK_WIDTH, DEFAULT_LIST_STYLE_ENV,
    DEFAULT_LIST_STYLE_ENVS, DEFAULT_MAX_CELL_LINES_ENV, DEFAULT_MAX_CELL_LINES_ENVS,
    DEFAULT_RECORD_STYLE_ENV, DEFAULT_RECORD_STYLE_ENVS, DEFAULT_ROW_SEPARATION_ENV,
    DEFAULT_ROW_SEPARATION_ENVS, DEFAULT_TABLE_BALANCE_ENV, DEFAULT_TABLE_BALANCE_ENVS,
    DEFAULT_TABLE_FIT_ENV, DEFAULT_TABLE_FIT_ENVS, Frame, RecordStyle, RenderOptions,
    RowSeparation, WidthBalance,
};
#[cfg(feature = "highlight")]
pub use crate::render::{
    DEFAULT_SYNTAX_THEME, DEFAULT_SYNTAX_THEME_ENV, DEFAULT_SYNTAX_THEME_ENVS,
};
#[cfg(feature = "render")]
pub use crate::theme::Theme;
#[cfg(feature = "usage")]
pub use crate::usage::{
    HiddenCommands, SpecOptions, mount_directives, mount_line, spec, spec_bin, spec_with, take,
    take_with,
};
#[cfg(feature = "view")]
pub use crate::view::{
    Captured, DEFAULT_JSON_LAYOUT_ENV, DEFAULT_JSON_LAYOUT_ENVS, Destination, JsonLayout, Outcome,
    Present, View,
};
pub use crate::{
    color::ColorMode,
    format::FormatName,
    model::{Envelope, ErrorBody, SCHEMA_VERSION, Suggestion},
};
#[cfg(feature = "skill")]
pub use crate::{skill, topic};
