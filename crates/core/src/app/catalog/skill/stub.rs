//! Configurable Tier 1 `SKILL.md` stub specification (`StubConfig`).
//!
//! Every part of the Tier 1 stub carries sane defaults in `ctl-core` and can be
//! replaced or cleared by the CLI without hardcoding prose or policy.

use super::SkillReference;
use crate::document::{Document, ListEntry, Text};

/// Default maximum line count verified for Tier 1 stubs (`40`).
pub const DEFAULT_STUB_MAX_LINES: usize = 40;

/// Default section heading for live-guide usage instructions in Tier 1 stubs.
pub const DEFAULT_STUB_GUIDANCE_HEADING: &str = "Live guide";

/// Default section heading for topic/schema discovery pointers in Tier 1 stubs.
pub const DEFAULT_STUB_DISCOVERY_HEADING: &str = "Deep dives and exact schemas";

/// Configurable structure, wording, and line measure for Tier 1 `SKILL.md`
/// stubs (`<cli> skill --stub`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StubConfig {
    pub(super) intro: Option<Text>,
    pub(super) guidance_heading: Text,
    pub(super) guidance: Option<Document>,
    pub(super) discovery_heading: Text,
    pub(super) discovery_entries: Option<Vec<ListEntry>>,
    pub(super) references: Vec<SkillReference>,
    pub(super) max_lines: Option<usize>,
}

impl Default for StubConfig {
    fn default() -> Self {
        Self::new()
    }
}

impl StubConfig {
    /// Start a stub configuration using `ctl-core`'s defaults: standard
    /// live-guide guidance, discovery pointers, and a 40-line budget.
    #[must_use]
    pub fn new() -> Self {
        Self {
            intro: None,
            guidance_heading: Text::plain(DEFAULT_STUB_GUIDANCE_HEADING),
            guidance: None,
            discovery_heading: Text::plain(DEFAULT_STUB_DISCOVERY_HEADING),
            discovery_entries: None,
            references: Vec::new(),
            max_lines: Some(DEFAULT_STUB_MAX_LINES),
        }
    }

    /// Add an optional non-redundant introductory paragraph right below the
    /// `# <name>` heading. Omitted by default so the stub never repeats the
    /// YAML frontmatter `description`.
    #[must_use]
    pub fn intro(mut self, intro: impl Into<Text>) -> Self {
        self.intro = Some(intro.into());
        self
    }

    /// Replace the heading used for the live-guide section.
    #[must_use]
    pub fn guidance_heading(mut self, heading: impl Into<Text>) -> Self {
        self.guidance_heading = heading.into();
        self
    }

    /// Replace the default live-guide section body with a custom [`Document`]
    /// (or any single block via [`Into<Document>`]). Passing an empty
    /// `Document::new()` omits the section.
    #[must_use]
    pub fn guidance(mut self, body: impl Into<Document>) -> Self {
        self.guidance = Some(body.into());
        self
    }

    /// Omit the default live-guide section completely.
    #[must_use]
    pub fn without_guidance(mut self) -> Self {
        self.guidance = Some(Document::new());
        self
    }

    /// Replace the heading used for the discovery pointers section.
    #[must_use]
    pub fn discovery_heading(mut self, heading: impl Into<Text>) -> Self {
        self.discovery_heading = heading.into();
        self
    }

    /// Replace the default discovery bullet entries with custom [`ListEntry`]
    /// values. Passing an empty iterator omits the section.
    #[must_use]
    pub fn discovery_entries(
        mut self,
        entries: impl IntoIterator<Item = impl Into<ListEntry>>,
    ) -> Self {
        self.discovery_entries = Some(entries.into_iter().map(Into::into).collect());
        self
    }

    /// Omit the default discovery pointers section completely.
    #[must_use]
    pub fn without_discovery(mut self) -> Self {
        self.discovery_entries = Some(Vec::new());
        self
    }

    /// Append an offline reference link listed under `## Offline references`.
    #[must_use]
    pub fn reference(mut self, reference: SkillReference) -> Self {
        self.references.push(reference);
        self
    }

    /// Set the maximum allowed line count checked by
    /// [`SkillDoc::check`](super::SkillDoc::check), or `None` to disable the
    /// stub line check.
    #[must_use]
    pub const fn max_lines(mut self, limit: Option<usize>) -> Self {
        self.max_lines = limit;
        self
    }

    /// Configured maximum line count, if enforced.
    #[must_use]
    pub const fn line_limit(&self) -> Option<usize> {
        self.max_lines
    }
}
