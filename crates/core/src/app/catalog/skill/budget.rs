//! Complexity-scaled line budget policy for live Tier 2 skill guides.

use serde_json::Value;

use crate::catalog::CommandCatalog;

/// Parameters for [`SkillBudget::Scaled`], scaling the allowed Tier 2 line
/// count with the CLI's command, option, enum-variant, and topic complexity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BudgetFormula {
    /// Baseline lines allowed for any CLI before complexity scaling.
    pub base_lines: usize,
    /// Additional lines per visible skill command.
    pub per_command: usize,
    /// Additional lines per declared input property across visible commands.
    pub per_property: usize,
    /// Additional lines per enumerated choice or union variant.
    pub per_variant: usize,
    /// Additional lines per registered deep-dive topic.
    pub per_topic: usize,
    /// Lower clamp on the computed budget.
    pub min_lines: usize,
    /// Upper clamp on the computed budget.
    pub max_lines: usize,
}

impl Default for BudgetFormula {
    fn default() -> Self {
        Self::new()
    }
}

impl BudgetFormula {
    /// Default scaling formula: `120 + 4*commands + 2*properties + variants +
    /// 2*topics`, clamped to `[100, 320]`.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            base_lines: 120,
            per_command: 4,
            per_property: 2,
            per_variant: 1,
            per_topic: 2,
            min_lines: 100,
            max_lines: 320,
        }
    }

    /// Set the baseline line allowance before complexity terms.
    #[must_use]
    pub const fn base_lines(mut self, lines: usize) -> Self {
        self.base_lines = lines;
        self
    }

    /// Set the lower clamp on the computed line budget.
    #[must_use]
    pub const fn min_lines(mut self, lines: usize) -> Self {
        self.min_lines = lines;
        self
    }

    /// Set the upper clamp on the computed line budget.
    #[must_use]
    pub const fn max_lines(mut self, lines: usize) -> Self {
        self.max_lines = lines;
        self
    }

    /// Compute the line ceiling for `catalog` and `topic_count`.
    #[must_use]
    pub fn limit_for(self, catalog: &CommandCatalog, topic_count: usize) -> usize {
        let mut commands = 0usize;
        let mut properties = 0usize;
        let mut variants = 0usize;
        for entry in catalog.skill_commands() {
            commands += 1;
            if let Some(props) = entry
                .input_schema
                .get("properties")
                .and_then(Value::as_object)
            {
                properties += props.len();
                for schema in props.values() {
                    if let Some(choices) = schema.get("enum").and_then(Value::as_array) {
                        variants += choices.len();
                    }
                    if let Some(one_of) = schema.get("oneOf").and_then(Value::as_array) {
                        variants += one_of.len();
                    }
                    if let Some(any_of) = schema.get("anyOf").and_then(Value::as_array) {
                        variants += any_of.len();
                    }
                }
            }
        }
        let raw = self
            .base_lines
            .saturating_add(commands.saturating_mul(self.per_command))
            .saturating_add(properties.saturating_mul(self.per_property))
            .saturating_add(variants.saturating_mul(self.per_variant))
            .saturating_add(topic_count.saturating_mul(self.per_topic));
        raw.clamp(self.min_lines, self.max_lines.max(self.min_lines))
    }
}

/// Line-count budget policy checked by
/// [`SkillDoc::check`](super::SkillDoc::check).
///
/// The set is closed because a budget is either complexity-scaled, fixed to an
/// exact line count, or disabled.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SkillBudget {
    /// Scale the allowed line count from catalog complexity using
    /// `BudgetFormula`.
    Scaled(BudgetFormula),
    /// Enforce a fixed maximum line count.
    Fixed(usize),
    /// Disable line-budget checking.
    Unlimited,
}

impl Default for SkillBudget {
    fn default() -> Self {
        Self::Scaled(BudgetFormula::new())
    }
}

impl SkillBudget {
    /// Compute the effective maximum line count for `catalog` and
    /// `topic_count`, or `None` when [`Self::Unlimited`].
    #[must_use]
    pub fn limit_for(self, catalog: &CommandCatalog, topic_count: usize) -> Option<usize> {
        match self {
            Self::Scaled(formula) => Some(formula.limit_for(catalog, topic_count)),
            Self::Fixed(lines) => Some(lines),
            Self::Unlimited => None,
        }
    }
}
