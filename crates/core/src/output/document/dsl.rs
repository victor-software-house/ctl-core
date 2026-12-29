//! Hidden DSL completion and hover-doc targets referenced by `ctl-macros`.
//!
//! Never import or depend on this module directly: its items exist solely so
//! `rust-analyzer` can map spans from `skill!`, `topic!`, `doc!`, and `text!`
//! onto real documented Rust symbols for live autocomplete, hover docs,
//! semantic highlighting, and go-to-definition.

#[cfg(feature = "diagnostics")]
pub use crate::diagnostic::dsl as diagnostic;

/// Completion items surfaced by `rust-analyzer` inside `doc!`, `skill!`, and
/// `topic!` invocations.
pub mod completions {
    /// Block keywords available inside `doc!`, `section`, `topic!`, and
    /// `skill!` bodies.
    #[expect(
        non_camel_case_types,
        reason = "variant names match lowercase DSL block keywords for rust-analyzer completion"
    )]
    #[derive(Debug)]
    pub enum DocBlocks {
        /// Heading block (`h { ... }`).
        h {},
        /// Paragraph block (`p { ... }`).
        p {},
        /// Named section block (`section("Title") { ... }`).
        section {},
        /// Bulleted list block (`ul { li { ... } }`).
        ul {},
        /// Numbered list block (`ol { li { ... } }`).
        ol {},
        /// Compile-time arity-checked table (`table { head { ... } row { ... }
        /// }`).
        table {},
        /// Language-tagged code block, auto-dedented by default
        /// (`code_block("sh") { ... }`).
        code_block {},
        /// Preformatted verbatim block (`verbatim { ... }`).
        verbatim {},
        /// Key/value fields record (`fields { "key" => "value", }`).
        fields {},
        /// Severity notice block (`notice(warning) { ... }`).
        notice {},
        /// Horizontal divider rule (`rule;` or `rule { "Title" }`).
        rule,
    }

    /// Top-level frontmatter fields and body keywords available inside
    /// `skill! { ... }`.
    #[expect(
        non_camel_case_types,
        reason = "variant names match lowercase skill! keywords for rust-analyzer completion"
    )]
    #[derive(Debug)]
    pub enum SkillDirectives {
        /// Required `agentskills.io` skill description (`description: "..."` or
        /// `description: from_catalog`).
        description,
        /// Optional explicit `agentskills.io` skill name (`name: "verctl"`).
        name,
        /// Optional SPDX license identifier (`license: "MIT"`).
        license,
        /// Optional environment requirement note, max 500 chars
        /// (`compatibility: "..."`).
        compatibility,
        /// Pre-approved tool list (`allowed_tools: ["Bash(pm:*)"]`).
        allowed_tools,
        /// Ordered frontmatter metadata map (`metadata { "key" => "value", }`).
        metadata,
        /// Tier 1 stub configuration (`stub: StubConfig::new()...`).
        stub,
        /// Tier 1 stub intro override (`stub_intro: "..."`).
        stub_intro,
        /// Offline references for Tier 1 stub (`references { "path" => "title",
        /// }`).
        references,
        /// Tier 2 line budget override (`budget: SkillBudget::Unlimited`).
        budget,
        /// Trailing end-of-guide sentinel override (`sentinel:
        /// SkillSentinel::Disabled`).
        sentinel,
        /// Examples rendering layout (`examples_layout:
        /// ExamplesLayout::Sections`).
        examples_layout,
        /// Markdown projection options (`markdown:
        /// MarkdownOptions::new().aligned_tables()`).
        markdown,
        /// Align GFM pipe tables vertically across every rendered Markdown
        /// tier (`align_tables;`).
        align_tables,
        /// Named section block (`section("Title") { ... }`).
        section {},
        /// Live `## Commands` slot (`commands_slot;`).
        commands_slot,
        /// `## Examples` slot (`examples_slot;`).
        examples_slot,
        /// `## Output, input, and environment` slot (`environment_slot;`).
        environment_slot,
        /// `## Error kinds` slot (`errors_slot;`).
        errors_slot,
        /// `## Topics` index slot (`topics_slot;`).
        topics_slot,
        /// Usage examples map (`examples { "Summary" => "invocation", }`).
        examples {},
        /// Inline Tier 3 deep-dive topic (`topic("slug") { summary: "...", ...
        /// }`).
        topic {},
        /// Attach externally defined `SkillTopic` values (`topics [topics::a(),
        /// topics::b()]`).
        topics,
        /// Heading block (`h { ... }`).
        h {},
        /// Paragraph block (`p { ... }`).
        p {},
        /// Bulleted list block (`ul { li { ... } }`).
        ul {},
        /// Numbered list block (`ol { li { ... } }`).
        ol {},
        /// Structured table block (`table { head { ... } row { ... } }`).
        table {},
        /// Auto-dedented code block (`code_block("sh") { ... }`).
        code_block {},
        /// Preformatted verbatim block (`verbatim { ... }`).
        verbatim {},
        /// Aligned key/value fields (`fields { "key" => "value", }`).
        fields {},
        /// Severity notice (`notice(warning) { ... }`).
        notice {},
        /// Horizontal rule (`rule;` or `rule { "Title" }`).
        rule,
    }

    /// Top-level frontmatter fields and body keywords available inside
    /// `topic! { slug: "slug", ... }` and inline `topic("slug") { ... }`.
    #[expect(
        non_camel_case_types,
        reason = "variant names match lowercase topic! keywords for rust-analyzer completion"
    )]
    #[derive(Debug)]
    pub enum TopicDirectives {
        /// Required topic slug (`slug: "projections"`, standalone `topic!`
        /// only).
        slug,
        /// Required one-line topic summary (`summary: "..."`).
        summary,
        /// Alternative topic names (`aliases: ["presets"]`).
        aliases,
        /// Search keywords for similarity matching (`keywords: ["env",
        /// "paths"]`).
        keywords,
        /// Heading block (`h { ... }`).
        h {},
        /// Paragraph block (`p { ... }`).
        p {},
        /// Named section block (`section("Title") { ... }`).
        section {},
        /// Bulleted list block (`ul { li { ... } }`).
        ul {},
        /// Numbered list block (`ol { li { ... } }`).
        ol {},
        /// Structured table block (`table { head { ... } row { ... } }`).
        table {},
        /// Auto-dedented code block (`code_block("sh") { ... }`).
        code_block {},
        /// Preformatted verbatim block (`verbatim { ... }`).
        verbatim {},
        /// Aligned key/value fields (`fields { "key" => "value", }`).
        fields {},
        /// Severity notice (`notice(warning) { ... }`).
        notice {},
        /// Horizontal rule (`rule;` or `rule { "Title" }`).
        rule,
    }
}

/// Documented inline role symbols referenced by `const _: fn()` probes so
/// `rust-analyzer` provides hover docs, autocomplete, and go-to-definition
/// inside `text!`, `p { ... }`, and `li { ... }`.
pub mod inline {
    /// Plain span(s) (`Role::Plain`).
    pub const fn plain() {}

    /// Inline code span(s) (`Role::Code`). Accepts a string, array/slice/Vec
    /// (joined by `", "`), an optional custom separator (`code(list, "/")`), or
    /// nested spans (`code { ... }`).
    pub const fn code() {}

    /// Domain identifier span(s) (`Role::Id`).
    pub const fn id() {}

    /// Metavar placeholder span(s) (`Role::Metavar`, e.g. `<FILE>`).
    pub const fn metavar() {}

    /// Muted secondary span(s) (`Role::Muted`).
    pub const fn muted() {}

    /// Strong emphasis span(s) (`Role::Strong`: bold in terminal, `**...**` in
    /// Markdown).
    pub const fn strong() {}

    /// Mild emphasis span(s) (`Role::Emphasis`: italic in terminal, `*...*` in
    /// Markdown).
    pub const fn em() {}

    /// Positive outcome span(s) (`Role::Success`).
    pub const fn success() {}

    /// Warning span(s) (`Role::Warning`).
    pub const fn warning() {}

    /// Error span(s) (`Role::Error`).
    pub const fn error() {}

    /// Heading-styled span(s) (`Role::Heading`).
    pub const fn heading() {}

    /// Hyperlink span (`link(url, "label")` or `link(url) { ... }`).
    pub const fn link() {}

    /// Explicit hard line break (`br;`: `\\\n` in Markdown, `<br>` in tables,
    /// tight newline in terminal output).
    pub const fn br() {}
}
