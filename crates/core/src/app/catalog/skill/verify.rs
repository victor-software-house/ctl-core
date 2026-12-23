//! Contract, frontmatter, budget, and stub verification for [`SkillDoc`].

use std::collections::BTreeSet;
use std::error::Error;
use std::fmt;

use super::{SkillDoc, SkillPart};
use crate::catalog::CommandCatalog;
use crate::document::{Block, Document, Span};

/// Policy controlling whether [`SkillDoc::check_with`] requires usage examples.
///
/// The set is closed because example verification is either required or
/// skipped.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum ExampleRequirement {
    /// Require at least one usage example (in `CommandExample`,
    /// `SkillDoc::example`, or a [`CodeBlock`](crate::document::CodeBlock)
    /// inside a section).
    #[default]
    Required,
    /// Skip checking for usage examples.
    Optional,
}

/// Verification options passed to [`SkillDoc::check_with`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SkillCheckPolicy {
    /// Whether the guide must contain usage examples.
    pub examples: ExampleRequirement,
}

impl SkillCheckPolicy {
    /// Default strict policy requiring valid frontmatter, unique topics, usage
    /// examples, stub line bounds, and compliance with the configured
    /// [`SkillBudget`](super::SkillBudget).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            examples: ExampleRequirement::Required,
        }
    }

    /// Set whether usage examples are required.
    #[must_use]
    pub const fn examples(mut self, requirement: ExampleRequirement) -> Self {
        self.examples = requirement;
        self
    }
}

/// One contract or drift violation reported by [`SkillDoc::check`] or
/// [`SkillDoc::check_stub`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SkillViolation {
    /// Short machine-friendly category such as `frontmatter`, `budget`,
    /// `stub_budget`, or `stub_drift`.
    pub check: &'static str,
    /// Plain description of what failed and how to fix it.
    pub message: String,
}

impl fmt::Display for SkillViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {}", self.check, self.message)
    }
}

/// Aggregated validation failure returned by [`SkillDoc::check`] and
/// [`SkillDoc::check_stub`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SkillCheckError {
    violations: Vec<SkillViolation>,
}

impl SkillCheckError {
    pub(crate) fn new(violations: Vec<SkillViolation>) -> Self {
        Self { violations }
    }

    /// All contract violations discovered in deterministic order.
    #[must_use]
    pub fn violations(&self) -> &[SkillViolation] {
        &self.violations
    }
}

impl fmt::Display for SkillCheckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "skill contract failed with {} violation(s):",
            self.violations.len()
        )?;
        for violation in &self.violations {
            writeln!(f, "- {violation}")?;
        }
        Ok(())
    }
}

impl Error for SkillCheckError {}

/// Validate `doc` against `catalog` and `policy`.
pub(crate) fn check_doc(
    catalog: &CommandCatalog,
    doc: &SkillDoc,
    policy: SkillCheckPolicy,
) -> Result<(), SkillCheckError> {
    let mut violations = Vec::new();

    for error in doc
        .frontmatter
        .validate(&catalog.name, catalog.about.as_deref())
    {
        violations.push(SkillViolation {
            check: "frontmatter",
            message: error.to_string(),
        });
    }

    check_sections(doc, &mut violations);
    check_topics(doc, &mut violations);

    for reference in &doc.stub.references {
        if reference.path.trim().is_empty() || reference.title.trim().is_empty() {
            violations.push(SkillViolation {
                check: "reference",
                message: "offline reference path and title must not be empty".to_owned(),
            });
        }
    }

    if policy.examples == ExampleRequirement::Required && !has_usage_examples(catalog, doc) {
        violations.push(SkillViolation {
            check: "examples",
            message: "skill guide has no usage examples; register CommandExample, call SkillDoc::example, or include a CodeBlock in a section".to_owned(),
        });
    }

    if let Some(limit) = doc.stub.max_lines {
        let stub = doc.render_stub(catalog);
        let stub_lines = stub.lines().count();
        if stub_lines > limit {
            violations.push(SkillViolation {
                check: "stub_budget",
                message: format!(
                    "Tier 1 stub is {stub_lines} lines, exceeding StubConfig::max_lines of {limit} lines"
                ),
            });
        }
    }

    let guide = doc.render_guide(catalog);
    let actual_lines = guide.lines().count();
    if let Some(limit) = doc.budget.limit_for(catalog, doc.topics.len())
        && actual_lines > limit
    {
        violations.push(SkillViolation {
            check: "budget",
            message: format!(
                "live skill guide is {actual_lines} lines, exceeding complexity budget of {limit} lines; move detail into SkillTopic entries or raise SkillDoc::budget"
            ),
        });
    }

    if violations.is_empty() {
        Ok(())
    } else {
        Err(SkillCheckError::new(violations))
    }
}

fn check_sections(doc: &SkillDoc, violations: &mut Vec<SkillViolation>) {
    for part in &doc.parts {
        if let SkillPart::Section(section) = part {
            let title_empty = section
                .title()
                .spans()
                .iter()
                .all(|span| span.text().trim().is_empty());
            if title_empty {
                violations.push(SkillViolation {
                    check: "section",
                    message: "section heading must not be empty".to_owned(),
                });
            }
            if section.body().is_empty() {
                let heading: String = section.title().spans().iter().map(Span::text).collect();
                violations.push(SkillViolation {
                    check: "section",
                    message: format!("section `{heading}` body must not be empty"),
                });
            }
        }
    }
}

fn check_topics(doc: &SkillDoc, violations: &mut Vec<SkillViolation>) {
    let mut slugs = BTreeSet::new();
    for topic in &doc.topics {
        if !slugs.insert(topic.slug.as_str()) {
            violations.push(SkillViolation {
                check: "topic",
                message: format!("duplicate topic slug `{}`", topic.slug),
            });
        }
        if topic.summary.trim().is_empty() {
            violations.push(SkillViolation {
                check: "topic",
                message: format!("topic `{}` summary must not be empty", topic.slug),
            });
        }
        if topic.body.is_empty() {
            violations.push(SkillViolation {
                check: "topic",
                message: format!("topic `{}` body must not be empty", topic.slug),
            });
        }
    }

    for topic in &doc.topics {
        for alias in &topic.aliases {
            let norm = alias.trim().to_ascii_lowercase();
            if slugs.contains(norm.as_str()) && norm != topic.slug.as_str() {
                violations.push(SkillViolation {
                    check: "topic",
                    message: format!(
                        "topic `{}` alias `{alias}` collides with another topic slug",
                        topic.slug
                    ),
                });
            }
        }
    }
}

/// Validate `doc` and verify that `committed` matches `render_stub(catalog)`
/// byte for byte.
pub(crate) fn check_stub(
    catalog: &CommandCatalog,
    doc: &SkillDoc,
    committed: &str,
    policy: SkillCheckPolicy,
) -> Result<(), SkillCheckError> {
    let mut violations = match check_doc(catalog, doc, policy) {
        Ok(()) => Vec::new(),
        Err(error) => error.violations,
    };
    let expected = doc.render_stub(catalog);
    if committed != expected {
        violations.push(SkillViolation {
            check: "stub_drift",
            message: format!(
                "committed SKILL.md stub differs from `{} skill --stub` ({} bytes committed vs {} bytes expected); regenerate with `{} skill --stub`",
                catalog.name,
                committed.len(),
                expected.len(),
                catalog.name
            ),
        });
    }
    if violations.is_empty() {
        Ok(())
    } else {
        Err(SkillCheckError::new(violations))
    }
}

fn has_usage_examples(catalog: &CommandCatalog, doc: &SkillDoc) -> bool {
    if !doc.examples.is_empty() {
        return true;
    }
    if catalog
        .skill_commands()
        .any(|entry| !entry.examples.is_empty())
    {
        return true;
    }
    doc.parts.iter().any(|part| match part {
        SkillPart::Section(section) => document_has_code(section.body()),
        SkillPart::Block(block) => block_has_code(block),
        SkillPart::Commands
        | SkillPart::Examples
        | SkillPart::Environment
        | SkillPart::Errors
        | SkillPart::Topics => false,
    })
}

fn document_has_code(doc: &Document) -> bool {
    doc.blocks().iter().any(block_has_code)
}

fn block_has_code(block: &Block) -> bool {
    match block {
        Block::Code(_) => true,
        Block::Section(section) => document_has_code(section.body()),
        Block::List(list) => list
            .entries()
            .iter()
            .any(|item| document_has_code(item.body())),
        Block::Heading(_)
        | Block::Paragraph(_)
        | Block::Verbatim(_)
        | Block::Fields(_)
        | Block::Table(_)
        | Block::Notice(_)
        | Block::Rule(_) => false,
    }
}
