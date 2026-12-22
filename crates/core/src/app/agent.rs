//! Zero-subprocess agent shell detection and error-recovery policy.
//!
//! When a CLI runs inside a coding-agent environment, [`App`](crate::App) can
//! append targeted command help to stderr on non-machine exit-2 usage errors
//! while leaving exit-0 output and machine formats untouched.

use std::env;

/// Canonical environment variable that disables automatic agent-mode behaviour.
pub const DEFAULT_DISABLE_AGENT_MODE_ENV: &str = "CTL_NO_AGENT_MODE";

/// Exact environment variable names that indicate an AI agent shell when set
/// to a truthy value.
pub const DEFAULT_AGENT_ENV_VARS: &[&str] = &[
    "AI_AGENT",
    "CLAUDECODE",
    "CLAUDE_CODE",
    "GEMINI_CLI",
    "ANTIGRAVITY_AGENT",
    "OPENCODE_CLIENT",
    "AGENT",
];

/// Environment variable name prefixes that indicate an AI agent shell when any
/// matching variable is non-empty.
pub const DEFAULT_AGENT_ENV_PREFIXES: &[&str] = &["CODEX_", "CURSOR_"];

/// Policy controlling whether [`App`](crate::App) treats the current run as an
/// AI agent invocation for usage-error recovery.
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

/// Return whether the current process environment looks like an AI agent shell
/// and has not opted out via [`DEFAULT_DISABLE_AGENT_MODE_ENV`].
#[must_use]
pub fn resolved_is_agent() -> bool {
    resolved_is_agent_with_prefix(None)
}

/// Like [`resolved_is_agent`], also honouring `<PREFIX>_NO_AGENT_MODE` when
/// `env_prefix` is present.
#[must_use]
pub fn resolved_is_agent_with_prefix(env_prefix: Option<&str>) -> bool {
    let prefixed_disable = disable_name(env_prefix);
    let mut detected = false;
    for (key, val) in env::vars_os() {
        let Some(key) = key.to_str() else {
            continue;
        };
        let val = val.to_string_lossy();
        match classify_entry(key, val.as_ref(), prefixed_disable.as_deref()) {
            EnvSignal::Disabled => return false,
            EnvSignal::Agent => detected = true,
            EnvSignal::Neutral => {}
        }
    }
    detected
}

/// Pure environment predicate backing [`resolved_is_agent_with_prefix`].
///
/// Returns `false` when [`DEFAULT_DISABLE_AGENT_MODE_ENV`] or
/// `<PREFIX>_NO_AGENT_MODE` holds a truthy value (`1`, `true`, `yes`, or any
/// non-empty value other than `0`, `false`, `no`, `off`). Otherwise returns
/// `true` when any variable in [`DEFAULT_AGENT_ENV_VARS`] is truthy or any
/// variable starting with [`DEFAULT_AGENT_ENV_PREFIXES`] is non-empty.
#[must_use]
pub fn is_agent_in_env(vars: &[(&str, &str)], env_prefix: Option<&str>) -> bool {
    let prefixed_disable = disable_name(env_prefix);
    let mut detected = false;
    for &(key, val) in vars {
        match classify_entry(key, val, prefixed_disable.as_deref()) {
            EnvSignal::Disabled => return false,
            EnvSignal::Agent => detected = true,
            EnvSignal::Neutral => {}
        }
    }
    detected
}

enum EnvSignal {
    Disabled,
    Agent,
    Neutral,
}

fn disable_name(env_prefix: Option<&str>) -> Option<String> {
    env_prefix
        .filter(|prefix| !prefix.is_empty())
        .map(|prefix| format!("{prefix}_NO_AGENT_MODE"))
}

fn classify_entry(key: &str, val: &str, prefixed_disable: Option<&str>) -> EnvSignal {
    if (key == DEFAULT_DISABLE_AGENT_MODE_ENV || prefixed_disable == Some(key)) && is_truthy(val) {
        return EnvSignal::Disabled;
    }
    if DEFAULT_AGENT_ENV_VARS.contains(&key) && is_truthy(val) {
        return EnvSignal::Agent;
    }
    if DEFAULT_AGENT_ENV_PREFIXES
        .iter()
        .any(|prefix| key.starts_with(prefix))
        && !val.trim().is_empty()
    {
        return EnvSignal::Agent;
    }
    EnvSignal::Neutral
}

fn is_truthy(raw: &str) -> bool {
    let trimmed = raw.trim();
    !trimmed.is_empty()
        && !matches!(
            trimmed.to_ascii_lowercase().as_str(),
            "0" | "false" | "no" | "off"
        )
}

#[cfg(test)]
mod tests;
