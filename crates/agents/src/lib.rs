//! Zero-dependency coding-agent shell environment detection.
//!
//! `ctl-agents` inspects environment variables (and, for process detection,
//! terminal attachment) to identify whether a command runs inside a coding
//! agent without spawning subprocesses or probing the filesystem.
//!
//! Signal coverage aligns with `mise-agent-env`, `@vercel/detect-agent`, and
//! `unjs/std-env`:
//!
//! - Exact session markers avoid false positives on user profile directories
//!   such as `CODEX_HOME`, config variables such as `COPILOT_MODEL`, or generic
//!   CI variables such as bare `AGENT`.
//! - Compound guards distinguish IDE agent execution from interactive human
//!   terminals inside the same editor (`CURSOR_TRACE_ID` + Cursor's pager,
//!   `TERM_PROGRAM=kiro` on non-TTY streams, `REPLIT_MODE=assistant` +
//!   `REPL_ID`).
//! - `CTL_NO_AGENT_MODE` and `<PREFIX>_NO_AGENT_MODE` disable detection
//!   unconditionally when set to a truthy value.
//! - [`AgentDetection`] records only the [`Agent`] variant and the signal name
//!   that matched, never retaining raw environment values.
//!
//! ## Example
//!
//! ```
//! use ctl_agents::{Agent, AgentDetection, TerminalAttachment, detect_in_env};
//!
//! let vars = [("CLAUDECODE", "1")];
//! let found = detect_in_env(&vars, None, TerminalAttachment::NonInteractive);
//! assert_eq!(
//!     found.as_ref().map(AgentDetection::agent),
//!     Some(&Agent::ClaudeCode)
//! );
//! assert_eq!(
//!     found.as_ref().map(AgentDetection::signal),
//!     Some("CLAUDECODE")
//! );
//! ```
//!
//! ## Cargo features
//!
//! This crate has no optional features and depends only on `std`.
#![cfg_attr(docsrs, feature(doc_cfg))]

use std::{
    env, fmt,
    io::{self, IsTerminal as _},
};

mod detect;

use detect::detect_in_env as detect_env;
pub use detect::{AGENT_ENV_VARS, is_scrubbed_env, is_scrubbed_env_key};

/// Canonical environment variable that disables automatic agent-mode behaviour.
pub const DEFAULT_DISABLE_AGENT_MODE_ENV: &str = "CTL_NO_AGENT_MODE";

/// Identified coding-agent environment.
///
/// New agents can join this enum in a minor release, so matches outside
/// `ctl-agents` end with a wildcard arm.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum Agent {
    /// Amazon Q Developer CLI.
    AmazonQ,
    /// Sourcegraph Amp.
    Amp,
    /// Google Antigravity.
    Antigravity,
    /// Augment Code.
    Augment,
    /// Anthropic Claude Code.
    ClaudeCode,
    /// Anthropic Claude Cowork.
    ClaudeCowork,
    /// Cline.
    Cline,
    /// `CodeBuddy`.
    CodeBuddy,
    /// `OpenAI` Codex.
    Codex,
    /// GitHub Copilot CLI or agent.
    Copilot,
    /// Charm Crush.
    Crush,
    /// Cursor agent execution.
    Cursor,
    /// Cognition Devin.
    Devin,
    /// Firebender.
    Firebender,
    /// Google Gemini CLI.
    Gemini,
    /// Block Goose.
    Goose,
    /// xAI Grok agent.
    Grok,
    /// iFlow CLI.
    IFlow,
    /// `JetBrains` Junie.
    Junie,
    /// AWS Kiro.
    Kiro,
    /// `OpenCode`.
    OpenCode,
    /// `OpenHands`.
    OpenHands,
    /// Pi coding agent.
    Pi,
    /// Qwen Code.
    Qwen,
    /// Replit Assistant.
    Replit,
    /// Roo Code.
    RooCode,
    /// `ByteDance` Trae.
    Trae,
    /// `VeCli`.
    VeCli,
    /// Warp Oz agent.
    Warp,
    /// Explicit agent name declared via `AI_AGENT` that does not map to a
    /// built-in variant.
    Custom(String),
}

impl Agent {
    /// Canonical lowercase kebab-case identifier for this agent.
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Self::AmazonQ => "amazon-q",
            Self::Amp => "amp",
            Self::Antigravity => "antigravity",
            Self::Augment => "augment",
            Self::ClaudeCode => "claude-code",
            Self::ClaudeCowork => "claude-cowork",
            Self::Cline => "cline",
            Self::CodeBuddy => "codebuddy",
            Self::Codex => "codex",
            Self::Copilot => "copilot",
            Self::Crush => "crush",
            Self::Cursor => "cursor",
            Self::Devin => "devin",
            Self::Firebender => "firebender",
            Self::Gemini => "gemini",
            Self::Goose => "goose",
            Self::Grok => "grok",
            Self::IFlow => "iflow",
            Self::Junie => "junie",
            Self::Kiro => "kiro",
            Self::OpenCode => "opencode",
            Self::OpenHands => "openhands",
            Self::Pi => "pi",
            Self::Qwen => "qwen",
            Self::Replit => "replit",
            Self::RooCode => "roo-code",
            Self::Trae => "trae",
            Self::VeCli => "vecli",
            Self::Warp => "warp",
            Self::Custom(name) => name.as_str(),
        }
    }
}

impl fmt::Display for Agent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Result of detecting an active coding-agent shell.
///
/// Raw environment values are intentionally discarded because session markers
/// can hold sensitive identifiers or tokens.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct AgentDetection {
    agent: Agent,
    signal: &'static str,
}

impl AgentDetection {
    pub(crate) const fn new(agent: Agent, signal: &'static str) -> Self {
        Self { agent, signal }
    }

    /// Detected agent identity.
    #[must_use]
    pub const fn agent(&self) -> &Agent {
        &self.agent
    }

    /// Environment variable name or compound signal label that matched.
    #[must_use]
    pub const fn signal(&self) -> &'static str {
        self.signal
    }
}

/// Whether standard I/O is attached to an interactive terminal.
///
/// The set is closed because a stream is either attached to a TTY or not.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum TerminalAttachment {
    /// Interactive human terminal attached to stdin or stdout.
    Interactive,
    /// Non-interactive pipe, file, or redirected agent stream.
    #[default]
    NonInteractive,
}

/// Policy controlling whether a CLI treats the current run as an AI agent
/// invocation.
///
/// The set is closed because agent mode is either detected automatically,
/// forced on, or forced off.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum AgentMode {
    /// Detect agent shells from standard environment variables while honouring
    /// `CTL_NO_AGENT_MODE` and `<ENV_PREFIX>_NO_AGENT_MODE`.
    #[default]
    Auto,
    /// Treat every run as an agent invocation regardless of environment
    /// variables.
    Always,
    /// Disable agent-mode behaviour regardless of environment variables.
    Never,
}

impl AgentMode {
    /// Resolve whether agent mode is active for `env_prefix` by reading the
    /// process environment when `self` is [`Self::Auto`].
    #[must_use]
    pub fn resolved_active(self, env_prefix: Option<&str>) -> bool {
        match self {
            Self::Auto => resolved_is_agent_with_prefix(env_prefix),
            Self::Always => true,
            Self::Never => false,
        }
    }
}

/// Detect an active coding agent from the current process environment while
/// honouring [`DEFAULT_DISABLE_AGENT_MODE_ENV`].
#[must_use]
pub fn resolved_detect() -> Option<AgentDetection> {
    resolved_detect_with_prefix(None)
}

/// Like [`resolved_detect`], also honouring `<PREFIX>_NO_AGENT_MODE` when
/// `env_prefix` is present.
#[must_use]
pub fn resolved_detect_with_prefix(env_prefix: Option<&str>) -> Option<AgentDetection> {
    let entries: Vec<(String, String)> = env::vars_os()
        .filter_map(|(key, val)| {
            let key = key.into_string().ok()?;
            Some((key, val.to_string_lossy().into_owned()))
        })
        .collect();
    let pairs: Vec<(&str, &str)> = entries
        .iter()
        .map(|(key, val)| (key.as_str(), val.as_str()))
        .collect();
    let attachment = if io::stdin().is_terminal() || io::stdout().is_terminal() {
        TerminalAttachment::Interactive
    } else {
        TerminalAttachment::NonInteractive
    };
    detect_env(&pairs, env_prefix, attachment)
}

/// Return whether the current process environment looks like a coding-agent
/// shell and has not opted out via [`DEFAULT_DISABLE_AGENT_MODE_ENV`].
#[must_use]
pub fn resolved_is_agent() -> bool {
    resolved_detect().is_some()
}

/// Like [`resolved_is_agent`], also honouring `<PREFIX>_NO_AGENT_MODE` when
/// `env_prefix` is present.
#[must_use]
pub fn resolved_is_agent_with_prefix(env_prefix: Option<&str>) -> bool {
    resolved_detect_with_prefix(env_prefix).is_some()
}

/// Pure environment detector backing [`resolved_detect_with_prefix`].
///
/// Pass [`TerminalAttachment::Interactive`] when simulating an interactive
/// human terminal; compound guards such as `TERM_PROGRAM=kiro` only match under
/// [`TerminalAttachment::NonInteractive`].
#[must_use]
pub fn detect_in_env(
    vars: &[(&str, &str)],
    env_prefix: Option<&str>,
    attachment: TerminalAttachment,
) -> Option<AgentDetection> {
    detect_env(vars, env_prefix, attachment)
}

/// Pure boolean predicate returning whether `vars` matches an active coding
/// agent without opting out via [`DEFAULT_DISABLE_AGENT_MODE_ENV`] or
/// `<PREFIX>_NO_AGENT_MODE`.
#[must_use]
pub fn is_agent_in_env(vars: &[(&str, &str)], env_prefix: Option<&str>) -> bool {
    detect_env(vars, env_prefix, TerminalAttachment::NonInteractive).is_some()
}

#[cfg(test)]
mod tests;

/// The README's example, compiled and run as a doctest.
#[doc = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/README.md"))]
#[cfg(doctest)]
pub struct ReadmeDoctests;
