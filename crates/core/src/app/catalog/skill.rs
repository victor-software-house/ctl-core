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

use super::{CommandCatalog, CommandExample};
use crate::app::error_body::similarity;
use crate::document::{Block, Document, Section, Text};

mod budget;
mod frontmatter;
mod render;
mod stub;
mod verify;

pub use budget::{BudgetFormula, SkillBudget};
pub use frontmatter::{
    FrontmatterError, MAX_COMPATIBILITY_LEN, MAX_SKILL_DESCRIPTION_LEN, MAX_SKILL_NAME_LEN,
    SkillDescription, SkillFrontmatter, SkillName, TopicSlug,
};
pub use stub::{
    DEFAULT_STUB_DISCOVERY_HEADING, DEFAULT_STUB_GUIDANCE_HEADING, DEFAULT_STUB_MAX_LINES,
    StubConfig,
};
pub use verify::{ExampleRequirement, SkillCheckError, SkillCheckPolicy, SkillViolation};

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
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct SkillTopic {
    /// Validated canonical lowercase slug (`a-z`, `0-9`, `-`).
    pub slug: TopicSlug,
    /// One-line summary shown in the Tier 2 topics table and `--topics`.
    pub summary: String,
    /// Structured [`Document`] body rendered for `<cli> skill <slug>`.
    pub body: Document,
    /// Exact alternative names accepted by `<cli> skill <alias>`.
    pub aliases: Vec<String>,
    /// Extra search keywords considered by typo and similarity matching.
    pub keywords: Vec<String>,
}

impl SkillTopic {
    /// Create a deep-dive topic with its validated [`TopicSlug`], one-line
    /// summary, and structured [`Document`] body (or any single block via
    /// [`Into<Document>`]).
    #[must_use]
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
    #[must_use]
    pub fn alias(mut self, alias: impl Into<String>) -> Self {
        self.aliases.push(alias.into());
        self
    }

    /// Register a keyword used when ranking similarity suggestions for unknown
    /// topic queries.
    #[must_use]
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
pub struct SkillDoc {
    pub(super) frontmatter: SkillFrontmatter,
    pub(super) stub: StubConfig,
    pub(super) parts: Vec<SkillPart>,
    pub(super) examples: Vec<CommandExample>,
    pub(super) topics: Vec<SkillTopic>,
    pub(super) budget: SkillBudget,
    pub(super) sentinel: SkillSentinel,
    pub(super) omitted: OmittedSections,
}

impl Default for SkillDoc {
    fn default() -> Self {
        Self::new()
    }
}

impl SkillDoc {
    /// Create a default skill document deriving `name` and `description` from
    /// [`CommandCatalog`] with complexity-scaled line budgeting, configurable
    /// [`StubConfig`] defaults, and default sentinel enabled.
    #[must_use]
    pub fn new() -> Self {
        Self {
            frontmatter: SkillFrontmatter::default(),
            stub: StubConfig::new(),
            parts: Vec::new(),
            examples: Vec::new(),
            topics: Vec::new(),
            budget: SkillBudget::default(),
            sentinel: SkillSentinel::Default,
            omitted: OmittedSections::default(),
        }
    }

    /// Set the explicit `agentskills.io` skill name (overrides catalog name).
    #[must_use]
    pub fn name(mut self, name: SkillName) -> Self {
        self.frontmatter.name = Some(name.into_string());
        self
    }

    /// Set a validated `agentskills.io` skill description (overrides catalog
    /// `about`).
    #[must_use]
    pub fn description(mut self, description: SkillDescription) -> Self {
        self.frontmatter.description = Some(description.into_string());
        self
    }

    /// Set the `license` frontmatter field.
    #[must_use]
    pub fn license(mut self, license: impl Into<String>) -> Self {
        self.frontmatter.license = Some(license.into());
        self
    }

    /// Set the `compatibility` frontmatter field (maximum 500 characters).
    #[must_use]
    pub fn compatibility(mut self, compatibility: impl Into<String>) -> Self {
        self.frontmatter.compatibility = Some(compatibility.into());
        self
    }

    /// Insert one string-to-string `metadata` entry into the frontmatter.
    #[must_use]
    pub fn metadata(mut self, key: impl Into<String>, entry: impl Into<String>) -> Self {
        self.frontmatter.metadata.insert(key.into(), entry.into());
        self
    }

    /// Append one entry to `allowed-tools` in the frontmatter.
    #[must_use]
    pub fn allowed_tool(mut self, tool: impl Into<String>) -> Self {
        self.frontmatter.allowed_tools.push(tool.into());
        self
    }

    /// Replace the Tier 1 [`StubConfig`] controlling stub intro, guidance,
    /// discovery pointers, references, and stub line budget.
    #[must_use]
    pub fn stub(mut self, stub: StubConfig) -> Self {
        self.stub = stub;
        self
    }

    /// Override the introductory paragraph rendered in the Tier 1 stub.
    #[must_use]
    pub fn stub_intro(mut self, intro: impl Into<Text>) -> Self {
        self.stub = self.stub.intro(intro);
        self
    }

    /// Register an offline reference link rendered in the Tier 1 stub.
    #[must_use]
    pub fn reference(mut self, path: impl Into<String>, title: impl Into<String>) -> Self {
        self.stub = self.stub.reference(SkillReference::new(path, title));
        self
    }

    /// Append an author-written semantic section under `## <heading>`.
    #[must_use]
    pub fn section(mut self, heading: impl Into<Text>, body: impl Into<Document>) -> Self {
        self.parts
            .push(SkillPart::Section(Section::new(heading, body)));
        self
    }

    /// Append a standalone semantic [`Block`] directly into the Tier 2 guide.
    #[must_use]
    pub fn block(mut self, block: impl Into<Block>) -> Self {
        self.parts.push(SkillPart::Block(block.into()));
        self
    }

    /// Place the live `## Commands` table at this position in the guide.
    #[must_use]
    pub fn commands_slot(mut self) -> Self {
        self.parts.push(SkillPart::Commands);
        self
    }

    /// Place the `## Examples` block at this position in the guide.
    #[must_use]
    pub fn examples_slot(mut self) -> Self {
        self.parts.push(SkillPart::Examples);
        self
    }

    /// Place the `## Output, input, and environment` block at this position.
    #[must_use]
    pub fn environment_slot(mut self) -> Self {
        self.parts.push(SkillPart::Environment);
        self
    }

    /// Place the `## Error kinds` table at this position.
    #[must_use]
    pub fn errors_slot(mut self) -> Self {
        self.parts.push(SkillPart::Errors);
        self
    }

    /// Place the `## Topics` index at this position.
    #[must_use]
    pub fn topics_slot(mut self) -> Self {
        self.parts.push(SkillPart::Topics);
        self
    }

    /// Omit the auto-appended `## Commands` section.
    #[must_use]
    pub const fn omit_commands(mut self) -> Self {
        self.omitted.commands = true;
        self
    }

    /// Omit the auto-appended `## Examples` section.
    #[must_use]
    pub const fn omit_examples(mut self) -> Self {
        self.omitted.examples = true;
        self
    }

    /// Omit the auto-appended `## Output, input, and environment` section.
    #[must_use]
    pub const fn omit_environment(mut self) -> Self {
        self.omitted.environment = true;
        self
    }

    /// Omit the auto-appended `## Error kinds` section.
    #[must_use]
    pub const fn omit_errors(mut self) -> Self {
        self.omitted.errors = true;
        self
    }

    /// Omit the auto-appended `## Topics` section.
    #[must_use]
    pub const fn omit_topics(mut self) -> Self {
        self.omitted.topics = true;
        self
    }

    /// Add one top-level usage example to the `## Examples` section.
    #[must_use]
    pub fn example(mut self, summary: impl Into<String>, invocation: impl Into<String>) -> Self {
        self.examples.push(CommandExample::new(summary, invocation));
        self
    }

    /// Register a Tier 3 deep-dive [`SkillTopic`] served by
    /// `<cli> skill <slug>`.
    #[must_use]
    pub fn topic(mut self, topic: SkillTopic) -> Self {
        self.topics.push(topic);
        self
    }

    /// Configure the Tier 2 line-budget policy checked by [`Self::check`].
    #[must_use]
    pub const fn budget(mut self, budget: SkillBudget) -> Self {
        self.budget = budget;
        self
    }

    /// Set a fixed maximum line count for Tier 2 guides.
    #[must_use]
    pub const fn max_lines(mut self, lines: usize) -> Self {
        self.budget = SkillBudget::Fixed(lines);
        self
    }

    /// Disable Tier 2 line-budget enforcement.
    #[must_use]
    pub const fn without_line_budget(mut self) -> Self {
        self.budget = SkillBudget::Unlimited;
        self
    }

    /// Configure a custom trailing end-of-guide sentinel line.
    #[must_use]
    pub fn sentinel(mut self, marker: impl Into<String>) -> Self {
        self.sentinel = SkillSentinel::Custom(marker.into());
        self
    }

    /// Omit the trailing end-of-guide sentinel line.
    #[must_use]
    pub fn without_sentinel(mut self) -> Self {
        self.sentinel = SkillSentinel::Disabled;
        self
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
        render::render_stub(catalog, self)
    }

    /// Render Tier 2 compact live guide (`<cli> skill`) as GFM Markdown.
    #[must_use]
    pub fn render_guide(&self, catalog: &CommandCatalog) -> String {
        render::render_guide(catalog, self, render::FrontmatterInclusion::Omit)
    }

    /// Render Tier 2 live guide prefixed with `agentskills.io` YAML
    /// frontmatter (`<cli> skill --frontmatter`).
    #[must_use]
    pub fn render_guide_with_frontmatter(&self, catalog: &CommandCatalog) -> String {
        render::render_guide(catalog, self, render::FrontmatterInclusion::Include)
    }

    /// Render `--full` expanded guide with per-command input tables and every
    /// Tier 3 topic body as GFM Markdown.
    #[must_use]
    pub fn render_full(&self, catalog: &CommandCatalog) -> String {
        render::render_full(catalog, self, render::FrontmatterInclusion::Omit)
    }

    /// Render `--full` expanded guide prefixed with `agentskills.io` YAML
    /// frontmatter.
    #[must_use]
    pub fn render_full_with_frontmatter(&self, catalog: &CommandCatalog) -> String {
        render::render_full(catalog, self, render::FrontmatterInclusion::Include)
    }

    /// Render one Tier 3 topic guide (`<cli> skill <topic>`) as GFM Markdown,
    /// returning `None` when `query` matches no slug or alias.
    #[must_use]
    pub fn render_topic(&self, catalog: &CommandCatalog, query: &str) -> Option<String> {
        let topic = self.find_topic(query)?;
        Some(render::render_topic(catalog, self, topic))
    }

    /// Render the topic index table (`<cli> skill --topics`) as GFM Markdown.
    #[must_use]
    pub fn render_topics_index(&self, catalog: &CommandCatalog) -> String {
        render::render_topics_index(catalog, self)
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
