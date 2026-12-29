//! Error-recovering compile-time DSL proc-macros (`doc!`, `text!`, `skill!`,
//! `topic!`) for `ctl-core`.
//!
//! Every macro parses greedily over `proc_macro2::TokenStream` so partial or
//! malformed input recovers per item, emits valid surrounding code plus
//! dead-code completion probes carrying the cursor token's original `Span`, and
//! preserves full `rust-analyzer` autocomplete, hover docs, go-to-definition,
//! and per-token diagnostics with zero runtime binary overhead.
//!
//! Re-exported by `ctl-core` under its `document` and `skill` features.

mod cursor;
mod diagnostic;
mod parse_doc;
mod parse_doc_structured;
mod parse_inline;
mod parse_skill;
mod parse_topic;
mod validate;

#[cfg(test)]
mod tests;

use proc_macro::TokenStream;

/// Derive `ctl_core::diagnostic::IntoDiagnostic`, `From<Self> for Diagnostic`,
/// and `From<Self> for DiagnosticError` on a struct or enum using the shared
/// `text!` inline semantic DSL.
#[proc_macro_derive(Diagnostic, attributes(diagnostic))]
pub fn derive_diagnostic(input: TokenStream) -> TokenStream {
    diagnostic::expand(input.into()).into()
}

/// Build a semantic `ctl_core::document::Text` inline sequence in natural
/// left-to-right reading order.
///
/// Supports single-span and collection trait dispatch (`code("pm.lock")`,
/// `code(["-c", "-d"])`, `code(["-p", "-P"], "/")`), nested role blocks
/// (`strong { "Run " code("pm sync") }`), static or dynamic links
/// (`link("https://...", "label")` / `link(&url) { ... }`), hard line breaks
/// (`br;`), `@if`, `@for`, and `(expr)` splices.
#[proc_macro]
pub fn text(input: TokenStream) -> TokenStream {
    parse_inline::expand_text(input.into()).into()
}

/// Build a semantic `ctl_core::document::Document` tree with compile-time
/// table arity checking, auto-dedenting `code_block`, and `rust-analyzer`
/// completion probes.
#[proc_macro]
pub fn doc(input: TokenStream) -> TokenStream {
    parse_doc::expand_doc(input.into()).into()
}

/// Build a validated `ctl_core::catalog::skill::SkillDoc` with compile-time
/// required-field enforcement, reading-order frontmatter, dict-like
/// `examples`, inline or external topics, and `rust-analyzer` completion
/// probes.
#[proc_macro]
pub fn skill(input: TokenStream) -> TokenStream {
    parse_skill::expand_skill(input.into()).into()
}

/// Build a validated `ctl_core::catalog::skill::SkillTopic` with compile-time
/// `slug` and `summary` enforcement, frontmatter at the top, and structured
/// `Document` blocks below.
#[proc_macro]
pub fn topic(input: TokenStream) -> TokenStream {
    parse_topic::expand_topic(input.into()).into()
}
