//! Type-safe progressive `SKILL.md` generator backed by [`CommandCatalog`] and
//! [`Document`].
//!
//! Three progressive-disclosure tiers derive from one [`SkillDoc`] declaration,
//! built strictly as semantic [`Document`] trees and projected through
//! `ctl-core`'s own `markdown` and `pretty` renderers:
//!
//! 1. **Tier 1 (`<cli> skill --stub`):** portable ~20-line `agentskills.io`
//!    stub with configurable [`StubConfig`] sections and zero binary version
//!    churn.
//! 2. **Tier 2 (`<cli> skill`):** compact live guide combining structured
//!    [`Section`] / [`Block`] entries with live `CommandCatalog` tables and a
//!    configurable runtime end-of-guide sentinel.
//! 3. **Tier 3 (`<cli> skill <topic>`):** on-demand deep-dive guides with
//!    similarity matching on unknown topic names.
//!
//! Compile-time typestate builders and static validators in [`crate::skill!`]
//! and [`crate::topic!`] enforce required fields, valid slugs, and unique
//! topic names at compile time:
//!
//! ```compile_fail
//! use ctl_core::skill;
//!
//! let _missing_description = skill! {
//!     license: "MIT",
//! };
//! ```
//!
//! ```compile_fail
//! use ctl_core::topic;
//!
//! let _missing_summary = topic! {
//!     slug: "store",
//!     p { "Body." }
//! };
//! ```
//!
//! ```compile_fail
//! use ctl_core::skill;
//!
//! let _bad_name = skill! {
//!     name: "Invalid_Name",
//!     description: "Manage tasks.",
//! };
//! ```
//!
//! ```compile_fail
//! use ctl_core::skill;
//!
//! let _blank_description = skill! {
//!     description: "   ",
//! };
//! ```
//!
//! ```compile_fail
//! use ctl_core::skill;
//!
//! let _duplicate_topic = skill! {
//!     description: "Manage tasks.",
//!     topic("store") {
//!         summary: "Store",
//!         aliases: ["gc"],
//!         p { "One." }
//!     }
//!     topic("gc") {
//!         summary: "Duplicate",
//!         p { "Two." }
//!     }
//! };
//! ```

use std::collections::BTreeMap;

use bon::Builder;

use super::{CommandCatalog, CommandExample, ExamplesLayout};
use crate::app::error_body::similarity;
use crate::document::{Block, Document, Section, Text};
use crate::format::MarkdownOptions;

mod budget;
mod frontmatter;
mod render;
mod stub;
mod verify;

pub use budget::{BudgetFormula, SkillBudget};
pub use frontmatter::{
    FrontmatterError, MAX_COMPATIBILITY_LEN, MAX_SKILL_DESCRIPTION_LEN, MAX_SKILL_NAME_LEN,
    SkillDescription, SkillFrontmatter, SkillName, TopicSlug, assert_unique_topic_names,
    assert_valid_compatibility,
};
use render::{
    FrontmatterInclusion, render_full, render_guide, render_stub, render_topic, render_topics_index,
};
pub use stub::{
    DEFAULT_STUB_DISCOVERY_HEADING, DEFAULT_STUB_GUIDANCE_HEADING, DEFAULT_STUB_MAX_LINES,
    StubConfig,
};
pub use verify::{ExampleRequirement, SkillCheckError, SkillCheckPolicy, SkillViolation};

/// How a [`SkillDoc`] obtains its `agentskills.io` `description` frontmatter.
///
/// Closed set: a skill either supplies an explicit validated
/// [`SkillDescription`] or intentionally inherits the root command's Clap
/// `about` string from [`CommandCatalog`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DescriptionSource {
    /// Explicit validated skill description.
    Explicit(SkillDescription),
    /// Inherit `description` from the root command's Clap `about` field.
    FromCatalog,
}

impl From<SkillDescription> for DescriptionSource {
    fn from(description: SkillDescription) -> Self {
        Self::Explicit(description)
    }
}

/// One ordered element inside a Tier 2 [`SkillDoc`] guide.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum SkillPart {
    /// Author-written semantic [`Section`] (heading + nested [`Document`]).
    Section(Section),
    /// Standalone semantic [`Block`] inserted directly into the guide.
    Block(Block),
    /// Compact `CommandCatalog` summary table and schema pointer.
    Commands,
    /// Usage examples gathered from `CommandExample` and `SkillDoc::example`.
    Examples,
    /// Output format, `--input`, and environment binding summary.
    Environment,
    /// Documented error kinds and exit codes from `CommandCatalog`.
    Errors,
    /// Index of registered Tier 3 [`SkillTopic`] entries.
    Topics,
}

/// Controls the trailing end-of-guide sentinel appended to Tier 2 and Tier 3
/// outputs so agents can detect truncated stdout.
///
/// The set is closed because a sentinel is either ctl-core's default, a custom
/// marker string, or disabled.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum SkillSentinel {
    /// Emit `[<bin>:skill] end of guide v<version>` (or without `v<version>`
    /// when the binary has no version).
    #[default]
    Default,
    /// Emit an exact custom marker line.
    Custom(String),
    /// Omit the trailing sentinel line.
    Disabled,
}

/// One Tier 3 deep-dive topic served by `<cli> skill <slug>`.
#[derive(Clone, Debug, Eq, PartialEq, Builder)]
#[builder(derive(Debug))]
#[must_use = "attach this SkillTopic to SkillDoc"]
#[non_exhaustive]
pub struct SkillTopic {
    /// Validated canonical lowercase slug (`a-z`, `0-9`, `-`).
    pub slug: TopicSlug,
    /// One-line summary shown in the Tier 2 topics table and `--topics`.
    #[builder(into)]
    pub summary: String,
    /// Structured [`Document`] body rendered for `<cli> skill <slug>`.
    #[builder(into)]
    pub body: Document,
    /// Exact alternative names accepted by `<cli> skill <alias>`.
    #[builder(default, with = |items: impl IntoIterator<Item = impl Into<String>>| {
        items.into_iter().map(Into::into).collect()
    })]
    pub aliases: Vec<String>,
    /// Extra search keywords considered by typo and similarity matching.
    #[builder(default, with = |items: impl IntoIterator<Item = impl Into<String>>| {
        items.into_iter().map(Into::into).collect()
    })]
    pub keywords: Vec<String>,
}

impl SkillTopic {
    /// Create a deep-dive topic with its validated [`TopicSlug`], one-line
    /// summary, and structured [`Document`] body (or any single block via
    /// [`Into<Document>`]).
    pub fn new(slug: TopicSlug, summary: impl Into<String>, body: impl Into<Document>) -> Self {
        Self {
            slug,
            summary: summary.into(),
            body: body.into(),
            aliases: Vec::new(),
            keywords: Vec::new(),
        }
    }

    /// Register an alternative name that resolves directly to this topic.
    pub fn alias(mut self, alias: impl Into<String>) -> Self {
        self.aliases.push(alias.into());
        self
    }

    /// Register a keyword used when ranking similarity suggestions for unknown
    /// topic queries.
    pub fn keyword(mut self, keyword: impl Into<String>) -> Self {
        self.keywords.push(keyword.into());
        self
    }
}

/// One relative offline reference link listed in the Tier 1 `SKILL.md` stub.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SkillReference {
    /// Relative path inside the skill directory, such as
    /// `references/bootstrap.md`.
    pub path: String,
    /// Human-readable link title.
    pub title: String,
}

impl SkillReference {
    /// Create an offline reference link for the Tier 1 stub.
    #[must_use]
    pub fn new(path: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            title: title.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one independent opt-out flag per built-in catalog section"
)]
pub(super) struct OmittedSections {
    pub(super) commands: bool,
    pub(super) examples: bool,
    pub(super) environment: bool,
    pub(super) errors: bool,
    pub(super) topics: bool,
}

/// Declarative, type-safe skill document configuration attached to
/// [`App::skill`](crate::App::skill).
#[derive(Clone, Debug, Eq, PartialEq)]
#[must_use = "attach this SkillDoc to App::skill(...) or render it"]
pub struct SkillDoc {
    pub(super) frontmatter: SkillFrontmatter,
    pub(super) stub: StubConfig,
    pub(super) parts: Vec<SkillPart>,
    pub(super) examples: Vec<CommandExample>,
    pub(super) topics: Vec<SkillTopic>,
    pub(super) budget: SkillBudget,
    pub(super) sentinel: SkillSentinel,
    pub(super) examples_layout: ExamplesLayout,
    pub(super) markdown: MarkdownOptions,
    pub(super) omitted: OmittedSections,
}

#[bon::bon]
impl SkillDoc {
    /// Build a [`SkillDoc`] with compile-time enforcement of the required
    /// `description` field.
    ///
    /// Supply either `.description(SkillDescription::from_static(...))` or
    /// `.description_from_catalog()`.
    #[builder(
        builder_type = SkillDocBuilder,
        state_mod = skill_doc_builder,
        derive(Debug),
        start_fn = builder,
        finish_fn = build,
    )]
    pub fn from_builder(
        #[builder(into)] description: DescriptionSource,
        name: Option<SkillName>,
        #[builder(into)] license: Option<String>,
        #[builder(into)] compatibility: Option<String>,
        #[builder(default, with = |items: impl IntoIterator<Item = (impl Into<String>, impl Into<String>)>| {
            items.into_iter().map(|(key, val)| (key.into(), val.into())).collect()
        })]
        metadata: BTreeMap<String, String>,
        #[builder(default, with = |items: impl IntoIterator<Item = impl Into<String>>| {
            items.into_iter().map(Into::into).collect()
        })]
        allowed_tools: Vec<String>,
        #[builder(default)] stub: StubConfig,
        #[builder(default, with = |items: impl IntoIterator<Item = SkillPart>| items.into_iter().collect())]
        parts: Vec<SkillPart>,
        #[builder(default, with = |items: impl IntoIterator<Item = impl Into<CommandExample>>| {
            items.into_iter().map(Into::into).collect()
        })]
        examples: Vec<CommandExample>,
        #[builder(default, with = |items: impl IntoIterator<Item = SkillTopic>| items.into_iter().collect())]
        topics: Vec<SkillTopic>,
        #[builder(default)] budget: SkillBudget,
        #[builder(default)] sentinel: SkillSentinel,
        #[builder(default)] examples_layout: ExamplesLayout,
        #[builder(default)] markdown: MarkdownOptions,
    ) -> Self {
        let description = match description {
            DescriptionSource::Explicit(desc) => Some(desc.into_string()),
            DescriptionSource::FromCatalog => None,
        };
        Self {
            frontmatter: SkillFrontmatter {
                name: name.map(SkillName::into_string),
                description,
                license,
                compatibility,
                metadata,
                allowed_tools,
            },
            stub,
            parts,
            examples,
            topics,
            budget,
            sentinel,
            examples_layout,
            markdown,
            omitted: OmittedSections::default(),
        }
    }
}

impl<S: skill_doc_builder::State> SkillDocBuilder<S> {
    /// Inherit `description` from the root command's Clap `about` field.
    pub fn description_from_catalog(self) -> SkillDocBuilder<skill_doc_builder::SetDescription<S>>
    where
        S::Description: skill_doc_builder::IsUnset,
    {
        self.description(DescriptionSource::FromCatalog)
    }
}

impl Default for SkillDoc {
    fn default() -> Self {
        Self::from_catalog()
    }
}

impl SkillDoc {
    /// Create a minimal skill document that intentionally derives `name` and
    /// `description` from [`CommandCatalog`] with default complexity-scaled
    /// budgeting, [`StubConfig`] defaults, and default sentinel enabled.
    ///
    /// Prefer [`skill!`](crate::skill) or [`Self::builder`] for authored CLI
    /// skills so required fields are checked at compile time.
    pub fn from_catalog() -> Self {
        Self::builder().description_from_catalog().build()
    }

    /// Create a default skill document deriving `name` and `description` from
    /// [`CommandCatalog`].
    pub fn new() -> Self {
        Self::from_catalog()
    }

    /// Set the explicit `agentskills.io` skill name (overrides catalog name).
    pub fn name(mut self, name: SkillName) -> Self {
        self.frontmatter.name = Some(name.into_string());
        self
    }

    /// Set a validated `agentskills.io` skill description (overrides catalog
    /// `about`).
    pub fn description(mut self, description: SkillDescription) -> Self {
        self.frontmatter.description = Some(description.into_string());
        self
    }

    /// Set the `license` frontmatter field.
    pub fn license(mut self, license: impl Into<String>) -> Self {
        self.frontmatter.license = Some(license.into());
        self
    }

    /// Set the `compatibility` frontmatter field (maximum 500 characters).
    pub fn compatibility(mut self, compatibility: impl Into<String>) -> Self {
        self.frontmatter.compatibility = Some(compatibility.into());
        self
    }

    /// Insert one string-to-string `metadata` entry into the frontmatter.
    pub fn metadata(mut self, key: impl Into<String>, entry: impl Into<String>) -> Self {
        self.frontmatter.metadata.insert(key.into(), entry.into());
        self
    }

    /// Append one entry to `allowed-tools` in the frontmatter.
    pub fn allowed_tool(mut self, tool: impl Into<String>) -> Self {
        self.frontmatter.allowed_tools.push(tool.into());
        self
    }

    /// Append multiple entries to `allowed-tools` in the frontmatter.
    pub fn allowed_tools<I, S>(mut self, tools: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.frontmatter
            .allowed_tools
            .extend(tools.into_iter().map(Into::into));
        self
    }

    /// Replace the Tier 1 [`StubConfig`] controlling stub intro, guidance,
    /// discovery pointers, references, and stub line budget.
    pub fn stub(mut self, stub: StubConfig) -> Self {
        self.stub = stub;
        self
    }

    /// Override the introductory paragraph rendered in the Tier 1 stub.
    pub fn stub_intro(mut self, intro: impl Into<Text>) -> Self {
        self.stub = self.stub.intro(intro);
        self
    }

    /// Register an offline reference link rendered in the Tier 1 stub.
    pub fn reference(mut self, path: impl Into<String>, title: impl Into<String>) -> Self {
        self.stub = self.stub.reference(SkillReference::new(path, title));
        self
    }

    /// Append an author-written semantic section under `## <heading>`.
    pub fn section(mut self, heading: impl Into<Text>, body: impl Into<Document>) -> Self {
        self.parts
            .push(SkillPart::Section(Section::new(heading, body)));
        self
    }

    /// Append a standalone semantic [`Block`] directly into the Tier 2 guide.
    pub fn block(mut self, block: impl Into<Block>) -> Self {
        self.parts.push(SkillPart::Block(block.into()));
        self
    }

    /// Place the live `## Commands` table at this position in the guide.
    pub fn commands_slot(mut self) -> Self {
        self.parts.push(SkillPart::Commands);
        self
    }

    /// Place the `## Examples` block at this position in the guide.
    pub fn examples_slot(mut self) -> Self {
        self.parts.push(SkillPart::Examples);
        self
    }

    /// Place the `## Output, input, and environment` block at this position.
    pub fn environment_slot(mut self) -> Self {
        self.parts.push(SkillPart::Environment);
        self
    }

    /// Place the `## Error kinds` table at this position.
    pub fn errors_slot(mut self) -> Self {
        self.parts.push(SkillPart::Errors);
        self
    }

    /// Place the `## Topics` index at this position.
    pub fn topics_slot(mut self) -> Self {
        self.parts.push(SkillPart::Topics);
        self
    }

    /// Omit the auto-appended `## Commands` section.
    pub const fn omit_commands(mut self) -> Self {
        self.omitted.commands = true;
        self
    }

    /// Omit the auto-appended `## Examples` section.
    pub const fn omit_examples(mut self) -> Self {
        self.omitted.examples = true;
        self
    }

    /// Omit the auto-appended `## Output, input, and environment` section.
    pub const fn omit_environment(mut self) -> Self {
        self.omitted.environment = true;
        self
    }

    /// Omit the auto-appended `## Error kinds` section.
    pub const fn omit_errors(mut self) -> Self {
        self.omitted.errors = true;
        self
    }

    /// Omit the auto-appended `## Topics` section.
    pub const fn omit_topics(mut self) -> Self {
        self.omitted.topics = true;
        self
    }

    /// Add one top-level usage example to the `## Examples` section.
    pub fn example(mut self, summary: impl Into<Text>, invocation: impl Into<String>) -> Self {
        self.examples.push(CommandExample::new(summary, invocation));
        self
    }

    /// Add multiple top-level usage examples to the `## Examples` section.
    pub fn examples<I, E>(mut self, examples: I) -> Self
    where
        I: IntoIterator<Item = E>,
        E: Into<CommandExample>,
    {
        self.examples.extend(examples.into_iter().map(Into::into));
        self
    }

    /// Register a Tier 3 deep-dive [`SkillTopic`] served by
    /// `<cli> skill <slug>`.
    pub fn topic(mut self, topic: SkillTopic) -> Self {
        self.topics.push(topic);
        self
    }

    /// Register multiple Tier 3 deep-dive [`SkillTopic`] entries.
    pub fn extend_topics<I>(mut self, topics: I) -> Self
    where
        I: IntoIterator<Item = SkillTopic>,
    {
        self.topics.extend(topics);
        self
    }

    /// Configure the Tier 2 line-budget policy checked by [`Self::check`].
    pub const fn budget(mut self, budget: SkillBudget) -> Self {
        self.budget = budget;
        self
    }

    /// Set a fixed maximum line count for Tier 2 guides.
    pub const fn max_lines(mut self, lines: usize) -> Self {
        self.budget = SkillBudget::Fixed(lines);
        self
    }

    /// Disable Tier 2 line-budget enforcement.
    pub const fn without_line_budget(mut self) -> Self {
        self.budget = SkillBudget::Unlimited;
        self
    }

    /// Configure a custom trailing end-of-guide sentinel line.
    pub fn sentinel(mut self, marker: impl Into<String>) -> Self {
        self.sentinel = SkillSentinel::Custom(marker.into());
        self
    }

    /// Omit the trailing end-of-guide sentinel line.
    pub fn without_sentinel(mut self) -> Self {
        self.sentinel = SkillSentinel::Disabled;
        self
    }

    /// Choose how `## Examples` renders in both `<cli> skill` and `--help`.
    /// Defaults to [`ExamplesLayout::Auto`].
    pub const fn examples_layout(mut self, layout: ExamplesLayout) -> Self {
        self.examples_layout = layout;
        self
    }

    /// Configure GFM Markdown projection options (such as aligned pipe tables)
    /// applied to every rendered Markdown tier of this skill.
    pub const fn markdown(mut self, options: MarkdownOptions) -> Self {
        self.markdown = options;
        self
    }

    /// Pad GFM pipe tables in rendered Markdown tiers so column dividers align
    /// vertically.
    pub const fn align_tables(mut self) -> Self {
        self.markdown = self.markdown.aligned_tables();
        self
    }

    /// Configured [`ExamplesLayout`] policy.
    #[must_use]
    pub const fn configured_examples_layout(&self) -> ExamplesLayout {
        self.examples_layout
    }

    /// Configured [`MarkdownOptions`] used for Markdown projection.
    #[must_use]
    pub const fn markdown_options(&self) -> MarkdownOptions {
        self.markdown
    }

    /// Top-level [`CommandExample`] entries declared on this skill.
    #[must_use]
    pub fn configured_examples(&self) -> &[CommandExample] {
        &self.examples
    }

    /// Registered Tier 3 deep-dive topics.
    #[must_use]
    pub fn topics(&self) -> &[SkillTopic] {
        &self.topics
    }

    /// Configured Tier 1 stub settings.
    #[must_use]
    pub const fn stub_config(&self) -> &StubConfig {
        &self.stub
    }

    /// Look up one registered topic by exact slug or alias (case-insensitive).
    #[must_use]
    pub fn find_topic(&self, query: &str) -> Option<&SkillTopic> {
        let needle = query.trim();
        self.topics.iter().find(|topic| {
            topic.slug.as_str().eq_ignore_ascii_case(needle)
                || topic
                    .aliases
                    .iter()
                    .any(|alias| alias.eq_ignore_ascii_case(needle))
        })
    }

    /// Suggest up to 3 close topic slugs for an unknown `query`, matching
    /// against topic slugs, aliases, and keywords.
    #[must_use]
    pub fn suggest_topics(&self, query: &str) -> Vec<String> {
        let mut pairs: Vec<(&str, &str)> = Vec::new();
        for topic in &self.topics {
            pairs.push((topic.slug.as_str(), topic.slug.as_str()));
            for alias in &topic.aliases {
                pairs.push((alias.as_str(), topic.slug.as_str()));
            }
            for keyword in &topic.keywords {
                pairs.push((keyword.as_str(), topic.slug.as_str()));
            }
        }
        similarity::rank_labeled_candidates(query, &pairs, 3)
    }

    /// Build the semantic [`Document`] for the Tier 1 stub body (without YAML
    /// frontmatter).
    #[must_use]
    pub fn stub_document(&self, catalog: &CommandCatalog) -> Document {
        render::stub_document(catalog, self)
    }

    /// Build the semantic [`Document`] for the Tier 2 compact live guide.
    #[must_use]
    pub fn guide_document(&self, catalog: &CommandCatalog) -> Document {
        render::guide_document(catalog, self)
    }

    /// Build the semantic [`Document`] for the `--full` expanded guide.
    #[must_use]
    pub fn full_document(&self, catalog: &CommandCatalog) -> Document {
        render::full_document(catalog, self)
    }

    /// Build the semantic [`Document`] for one Tier 3 topic, or `None` when
    /// `query` matches no slug or alias.
    #[must_use]
    pub fn topic_document(&self, catalog: &CommandCatalog, query: &str) -> Option<Document> {
        let topic = self.find_topic(query)?;
        Some(render::topic_document(catalog, self, topic))
    }

    /// Build the semantic [`Document`] for the Tier 3 topics index.
    #[must_use]
    pub fn topics_index_document(&self, catalog: &CommandCatalog) -> Document {
        render::topics_index_document(catalog, self)
    }

    /// Render Tier 1 portable `SKILL.md` stub (`<cli> skill --stub`).
    #[must_use]
    pub fn render_stub(&self, catalog: &CommandCatalog) -> String {
        render_stub(catalog, self)
    }

    /// Render Tier 2 compact live guide (`<cli> skill`) as GFM Markdown.
    #[must_use]
    pub fn render_guide(&self, catalog: &CommandCatalog) -> String {
        render_guide(catalog, self, FrontmatterInclusion::Omit)
    }

    /// Render Tier 2 live guide prefixed with `agentskills.io` YAML
    /// frontmatter (`<cli> skill --frontmatter`).
    #[must_use]
    pub fn render_guide_with_frontmatter(&self, catalog: &CommandCatalog) -> String {
        render_guide(catalog, self, FrontmatterInclusion::Include)
    }

    /// Render `--full` expanded guide with per-command input tables and every
    /// Tier 3 topic body as GFM Markdown.
    #[must_use]
    pub fn render_full(&self, catalog: &CommandCatalog) -> String {
        render_full(catalog, self, FrontmatterInclusion::Omit)
    }

    /// Render `--full` expanded guide prefixed with `agentskills.io` YAML
    /// frontmatter.
    #[must_use]
    pub fn render_full_with_frontmatter(&self, catalog: &CommandCatalog) -> String {
        render_full(catalog, self, FrontmatterInclusion::Include)
    }

    /// Render one Tier 3 topic guide (`<cli> skill <topic>`) as GFM Markdown,
    /// returning `None` when `query` matches no slug or alias.
    #[must_use]
    pub fn render_topic(&self, catalog: &CommandCatalog, query: &str) -> Option<String> {
        let topic = self.find_topic(query)?;
        Some(render_topic(catalog, self, topic))
    }

    /// Render the topic index table (`<cli> skill --topics`) as GFM Markdown.
    #[must_use]
    pub fn render_topics_index(&self, catalog: &CommandCatalog) -> String {
        render_topics_index(catalog, self)
    }

    /// Validate frontmatter, topic slugs, usage examples, stub line limit, and
    /// Tier 2 complexity line budget against `catalog`.
    ///
    /// # Errors
    ///
    /// Returns [`SkillCheckError`] listing every contract violation.
    pub fn check(&self, catalog: &CommandCatalog) -> Result<(), SkillCheckError> {
        verify::check_doc(catalog, self, SkillCheckPolicy::new())
    }

    /// Like [`Self::check`], using an explicit [`SkillCheckPolicy`].
    ///
    /// # Errors
    ///
    /// Returns [`SkillCheckError`] listing every contract violation.
    pub fn check_with(
        &self,
        catalog: &CommandCatalog,
        policy: SkillCheckPolicy,
    ) -> Result<(), SkillCheckError> {
        verify::check_doc(catalog, self, policy)
    }

    /// Validate `self` and verify that `committed` matches
    /// [`Self::render_stub`] byte for byte.
    ///
    /// # Errors
    ///
    /// Returns [`SkillCheckError`] listing every contract or stub-drift
    /// violation.
    pub fn check_stub(
        &self,
        catalog: &CommandCatalog,
        committed: &str,
    ) -> Result<(), SkillCheckError> {
        verify::check_stub(catalog, self, committed, SkillCheckPolicy::new())
    }

    /// Like [`Self::check_stub`], using an explicit [`SkillCheckPolicy`].
    ///
    /// # Errors
    ///
    /// Returns [`SkillCheckError`] listing every contract or stub-drift
    /// violation.
    pub fn check_stub_with(
        &self,
        catalog: &CommandCatalog,
        committed: &str,
        policy: SkillCheckPolicy,
    ) -> Result<(), SkillCheckError> {
        verify::check_stub(catalog, self, committed, policy)
    }
}

#[cfg(test)]
mod tests;
