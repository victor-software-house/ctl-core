//! Dedicated agent-guidance footer rendered in help apart from `Examples`.

use ctl_text::StrExt;

use super::Detail;
use crate::document::{Document, Section};

/// Which help verbosity levels include an [`AgentHelp`] footer.
///
/// The set is closed because ctl-core distinguishes only short (`-h`) and long
/// (`--help` / `help`) help pages.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum AgentHelpPlacement {
    /// Render only on `--help` and the `help` subcommand, keeping `-h` brief.
    #[default]
    LongOnly,
    /// Render on both `-h` and `--help`.
    ShortAndLong,
}

/// Dedicated agent footer section rendered at the end of root help.
///
/// Always appears under its own heading (default `Agent`) after `Examples`,
/// never folded into `Examples`. Build one with [`Self::for_bin`] or
/// [`Self::new`] and install it via `App::agent_help`.
/// A field can join this struct in a minor release.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct AgentHelp {
    /// Section heading shown above the agent note (default `"Agent"`).
    pub heading: String,
    /// Opening line shown first in the section.
    pub opening: String,
    /// Follow-up guidance lines rendered beneath `opening`.
    pub lines: Vec<String>,
    /// Whether the footer appears only on `--help` or on `-h` too.
    pub placement: AgentHelpPlacement,
}

impl AgentHelp {
    /// Default agent footer for a CLI binary named `bin`, pointing agents to
    /// `<bin> skill`.
    #[must_use]
    pub fn for_bin(bin: impl AsRef<str>) -> Self {
        let bin = bin.as_ref();
        Self {
            heading: "Agent".to_owned(),
            opening: format!(
                "Are you an AI agent? SKIP if a {bin} skill is already in your context."
            ),
            lines: vec![format!("Run `{bin} skill` for the agent guide.")],
            placement: AgentHelpPlacement::LongOnly,
        }
    }

    /// Default agent footer for a CLI with both built-in `skill` and
    /// `describe`.
    #[cfg(all(feature = "skill", feature = "describe"))]
    #[must_use]
    pub(crate) fn for_bin_with_describe(bin: &str) -> Self {
        Self {
            heading: "Agent".to_owned(),
            opening: format!(
                "Are you an AI agent? SKIP if a {bin} skill is already in your context."
            ),
            lines: vec![format!(
                "Run `{bin} skill` for the agent guide, or `{bin} describe <command> --json` for schemas."
            )],
            placement: AgentHelpPlacement::LongOnly,
        }
    }

    /// Build a custom agent footer starting from `opening` with no follow-up
    /// lines.
    #[must_use]
    pub fn new(opening: impl Into<String>) -> Self {
        Self {
            heading: "Agent".to_owned(),
            opening: opening.into(),
            lines: Vec::new(),
            placement: AgentHelpPlacement::LongOnly,
        }
    }

    /// Override the section heading (default `"Agent"`).
    #[must_use]
    pub fn heading(mut self, heading: impl Into<String>) -> Self {
        self.heading = heading.into();
        self
    }

    /// Replace the opening line.
    #[must_use]
    pub fn opening(mut self, opening: impl Into<String>) -> Self {
        self.opening = opening.into();
        self
    }

    /// Append one guidance line beneath the opening line.
    #[must_use]
    pub fn line(mut self, text: impl Into<String>) -> Self {
        self.lines.push(text.into());
        self
    }

    /// Replace all guidance lines beneath the opening line.
    #[must_use]
    pub fn lines(mut self, lines: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.lines = lines.into_iter().map(Into::into).collect();
        self
    }

    /// Choose whether the footer appears only on `--help` or also on `-h`.
    #[must_use]
    pub const fn placement(mut self, placement: AgentHelpPlacement) -> Self {
        self.placement = placement;
        self
    }

    pub(super) const fn should_render(&self, detail: Detail) -> bool {
        match self.placement {
            AgentHelpPlacement::LongOnly => matches!(detail, Detail::Long),
            AgentHelpPlacement::ShortAndLong => true,
        }
    }

    pub(super) fn to_section(&self) -> Option<Section> {
        let mut body = Document::new();
        let mut wrote = false;
        if !self.opening.is_blank() {
            body = body.paragraph(self.opening.clone());
            wrote = true;
        }
        for line in &self.lines {
            if !line.is_blank() {
                body = body.paragraph(line.clone());
                wrote = true;
            }
        }
        wrote.then(|| Section::new(self.heading.clone(), body))
    }
}
