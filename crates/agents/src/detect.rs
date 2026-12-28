//! Signal table and pure environment classification for coding-agent detection.

use crate::{Agent, AgentDetection, DEFAULT_DISABLE_AGENT_MODE_ENV, TerminalAttachment};

/// Every environment variable name inspected by [`crate::detect_in_env`].
///
/// Test harnesses scrub this list (together with [`is_scrubbed_env_key`]) so
/// subprocess tests remain deterministic when executed from inside a coding
/// agent.
pub const AGENT_ENV_VARS: &[&str] = &[
    "AI_AGENT",
    "AGENT_CONTEXT_OUT",
    "AGENT_DISPLAY_OUT",
    "AMP_CURRENT_THREAD_ID",
    "ANTIGRAVITY_AGENT",
    "AUGMENT_AGENT",
    "AWS_EXECUTION_ENV",
    "CLAUDECODE",
    "CLAUDE_CODE",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_EXECPATH",
    "CLAUDE_CODE_IS_COWORK",
    "CLAUDE_CODE_SESSION_ID",
    "CLINE_ACTIVE",
    "CLINE_TASK_ID",
    "CODEBUDDY_AGENT",
    "CODEBUDDY_CLI",
    "CODEBUDDY_CODE",
    "CODEX_CI",
    "CODEX_SANDBOX",
    "CODEX_SANDBOX_NETWORK_DISABLED",
    "CODEX_THREAD_ID",
    "COPILOT_AGENT",
    "COPILOT_AGENT_JOB_ID",
    "COPILOT_AGENT_SESSION_ID",
    "COPILOT_CLI",
    "CRUSH",
    "CURSOR_AGENT",
    "CURSOR_EXTENSION_HOST_ROLE",
    "CURSOR_SANDBOX",
    "CURSOR_TRACE_ID",
    "DSH_SHELL",
    "FIREBENDER_TERMINAL",
    "GEMINI_CLI",
    "GOOSE_TERMINAL",
    "GROK_AGENT",
    "IFLOW_CLI",
    "JUNIE_DATA",
    "JUNIE_SHIM_PATH",
    "KIRO_AGENT_PATH",
    "OPENCODE",
    "OPENCODE_APP_INFO",
    "OPENCODE_BIN_PATH",
    "OPENCODE_CLIENT",
    "OPENCODE_MODES",
    "OPENCODE_PID",
    "OPENCODE_SERVER",
    "OZ_RUN_ID",
    "PI_CODING_AGENT",
    "QWEN_CODE",
    "REPLIT_MODE",
    "REPL_ID",
    "ROO_CODE_TASK_ID",
    "TRAE_AI_SHELL_ID",
    "VECLI_AGENT",
    "VECLI_SESSION_ID",
];

/// Return whether `key` is an agent detection signal or opt-out variable that
/// deterministic CLI test harnesses should scrub from child environments.
#[must_use]
pub fn is_scrubbed_env_key(key: &str) -> bool {
    key == DEFAULT_DISABLE_AGENT_MODE_ENV
        || key.ends_with("_NO_AGENT_MODE")
        || AGENT_ENV_VARS.contains(&key)
}

/// Return whether the `(key, value)` environment pair represents an active
/// coding-agent signal or opt-out variable that deterministic CLI test
/// harnesses should remove from child processes.
///
/// Unlike [`is_scrubbed_env_key`], this also catches compound value-based
/// signals (`TERM_PROGRAM=kiro`, `PS1`/`PROMPT_COMMAND` containing the
/// `OpenHands` marker, and `EDITOR` referencing Devin) without stripping
/// ordinary user settings such as `EDITOR=nvim`.
#[must_use]
pub fn is_scrubbed_env(key: &str, value: &str) -> bool {
    is_scrubbed_env_key(key)
        || (key == "TERM_PROGRAM" && value.trim().eq_ignore_ascii_case("kiro"))
        || ((key == "PS1" || key == "PROMPT_COMMAND") && value.contains(OPENHANDS_PROMPT_MARKER))
        || (key == "EDITOR" && value.to_ascii_lowercase().contains("devin"))
}

type ExactMarker = (&'static str, fn() -> Agent);

/// Ordered exact session-marker table: `(env_var_name, agent)`.
///
/// Only variables set by active agent sessions belong here. User config or
/// profile variables such as `CODEX_HOME`, `COPILOT_MODEL`,
/// `COPILOT_ALLOW_ALL`, `COPILOT_GITHUB_TOKEN`, and generic CI variables such
/// as bare `AGENT` are intentionally excluded.
const EXACT_MARKERS: &[ExactMarker] = &[
    ("CLAUDE_CODE_IS_COWORK", || Agent::ClaudeCowork),
    ("CLAUDECODE", || Agent::ClaudeCode),
    ("CLAUDE_CODE", || Agent::ClaudeCode),
    ("CLAUDE_CODE_ENTRYPOINT", || Agent::ClaudeCode),
    ("CLAUDE_CODE_SESSION_ID", || Agent::ClaudeCode),
    ("CLAUDE_CODE_EXECPATH", || Agent::ClaudeCode),
    ("AMP_CURRENT_THREAD_ID", || Agent::Amp),
    ("CODEX_THREAD_ID", || Agent::Codex),
    ("CODEX_SANDBOX", || Agent::Codex),
    ("CODEX_CI", || Agent::Codex),
    ("CODEX_SANDBOX_NETWORK_DISABLED", || Agent::Codex),
    ("CURSOR_AGENT", || Agent::Cursor),
    ("CURSOR_SANDBOX", || Agent::Cursor),
    ("COPILOT_AGENT_SESSION_ID", || Agent::Copilot),
    ("COPILOT_AGENT", || Agent::Copilot),
    ("COPILOT_CLI", || Agent::Copilot),
    ("COPILOT_AGENT_JOB_ID", || Agent::Copilot),
    ("GEMINI_CLI", || Agent::Gemini),
    ("ANTIGRAVITY_AGENT", || Agent::Antigravity),
    ("OPENCODE", || Agent::OpenCode),
    ("OPENCODE_PID", || Agent::OpenCode),
    ("OPENCODE_BIN_PATH", || Agent::OpenCode),
    ("OPENCODE_SERVER", || Agent::OpenCode),
    ("OPENCODE_APP_INFO", || Agent::OpenCode),
    ("OPENCODE_MODES", || Agent::OpenCode),
    ("OPENCODE_CLIENT", || Agent::OpenCode),
    ("CLINE_ACTIVE", || Agent::Cline),
    ("CLINE_TASK_ID", || Agent::Cline),
    ("ROO_CODE_TASK_ID", || Agent::RooCode),
    ("GOOSE_TERMINAL", || Agent::Goose),
    ("PI_CODING_AGENT", || Agent::Pi),
    ("AUGMENT_AGENT", || Agent::Augment),
    ("KIRO_AGENT_PATH", || Agent::Kiro),
    ("GROK_AGENT", || Agent::Grok),
    ("OZ_RUN_ID", || Agent::Warp),
    ("CRUSH", || Agent::Crush),
    ("QWEN_CODE", || Agent::Qwen),
    ("TRAE_AI_SHELL_ID", || Agent::Trae),
    ("FIREBENDER_TERMINAL", || Agent::Firebender),
    ("CODEBUDDY_CODE", || Agent::CodeBuddy),
    ("CODEBUDDY_CLI", || Agent::CodeBuddy),
    ("CODEBUDDY_AGENT", || Agent::CodeBuddy),
    ("VECLI_SESSION_ID", || Agent::VeCli),
    ("VECLI_AGENT", || Agent::VeCli),
    ("IFLOW_CLI", || Agent::IFlow),
    ("JUNIE_DATA", || Agent::Junie),
    ("JUNIE_SHIM_PATH", || Agent::Junie),
    ("DSH_SHELL", || Agent::Devin),
];

/// Pager string injected by Cursor's agent execution environment.
const CURSOR_AGENT_PAGER: &str = "head -n 10000 | cat";

/// `OpenHands` prompt marker embedded in `PS1` or `PROMPT_COMMAND`.
const OPENHANDS_PROMPT_MARKER: &str = "###PS1JSON###";

/// Pure environment classification backing [`crate::detect_in_env`].
pub(crate) fn detect_in_env(
    vars: &[(&str, &str)],
    env_prefix: Option<&str>,
    attachment: TerminalAttachment,
) -> Option<AgentDetection> {
    if is_opted_out(vars, env_prefix) {
        return None;
    }

    let ai_agent = lookup(vars, "AI_AGENT")
        .map(str::trim)
        .filter(|trimmed| is_truthy(trimmed));
    let named_ai_agent = ai_agent
        .filter(|trimmed| !is_generic_truthy(trimmed))
        .map(|trimmed| AgentDetection::new(parse_agent_name(trimmed), "AI_AGENT"));

    named_ai_agent
        .or_else(|| detect_exact_marker(vars))
        .or_else(|| detect_compound_signal(vars, attachment))
        .or_else(|| {
            ai_agent.map(|_| AgentDetection::new(Agent::Custom("ai-agent".to_owned()), "AI_AGENT"))
        })
}

fn is_opted_out(vars: &[(&str, &str)], env_prefix: Option<&str>) -> bool {
    let prefixed = env_prefix
        .filter(|prefix| !prefix.is_empty())
        .map(|prefix| format!("{prefix}_NO_AGENT_MODE"));
    vars.iter().any(|&(key, val)| {
        (key == DEFAULT_DISABLE_AGENT_MODE_ENV || prefixed.as_deref() == Some(key))
            && is_truthy(val)
    })
}

fn detect_exact_marker(vars: &[(&str, &str)]) -> Option<AgentDetection> {
    for &(marker, build_agent) in EXACT_MARKERS {
        if lookup(vars, marker).is_some_and(is_truthy) {
            return Some(AgentDetection::new(build_agent(), marker));
        }
    }
    None
}

fn detect_compound_signal(
    vars: &[(&str, &str)],
    attachment: TerminalAttachment,
) -> Option<AgentDetection> {
    lookup(vars, "CURSOR_EXTENSION_HOST_ROLE")
        .is_some_and(|val| val.trim().eq_ignore_ascii_case("agent-exec"))
        .then(|| AgentDetection::new(Agent::Cursor, "CURSOR_EXTENSION_HOST_ROLE"))
        .or_else(|| {
            (lookup(vars, "CURSOR_TRACE_ID").is_some_and(is_non_empty)
                && lookup(vars, "PAGER").is_some_and(|val| val.trim() == CURSOR_AGENT_PAGER))
            .then(|| AgentDetection::new(Agent::Cursor, "CURSOR_TRACE_ID+PAGER"))
        })
        .or_else(|| {
            (lookup(vars, "AGENT_CONTEXT_OUT").is_some_and(is_non_empty)
                && lookup(vars, "AGENT_DISPLAY_OUT").is_some_and(is_non_empty))
            .then(|| AgentDetection::new(Agent::Kiro, "AGENT_CONTEXT_OUT+AGENT_DISPLAY_OUT"))
        })
        .or_else(|| {
            (attachment == TerminalAttachment::NonInteractive
                && lookup(vars, "TERM_PROGRAM")
                    .is_some_and(|val| val.trim().eq_ignore_ascii_case("kiro")))
            .then(|| AgentDetection::new(Agent::Kiro, "TERM_PROGRAM"))
        })
        .or_else(|| {
            (lookup(vars, "REPLIT_MODE")
                .is_some_and(|val| val.trim().eq_ignore_ascii_case("assistant"))
                && lookup(vars, "REPL_ID").is_some_and(is_non_empty))
            .then(|| AgentDetection::new(Agent::Replit, "REPLIT_MODE+REPL_ID"))
        })
        .or_else(|| {
            lookup(vars, "AWS_EXECUTION_ENV")
                .is_some_and(|val| val.contains("AmazonQ-For-CLI"))
                .then(|| AgentDetection::new(Agent::AmazonQ, "AWS_EXECUTION_ENV"))
        })
        .or_else(|| {
            lookup(vars, "PS1")
                .is_some_and(|val| val.contains(OPENHANDS_PROMPT_MARKER))
                .then(|| AgentDetection::new(Agent::OpenHands, "PS1"))
        })
        .or_else(|| {
            lookup(vars, "PROMPT_COMMAND")
                .is_some_and(|val| val.contains(OPENHANDS_PROMPT_MARKER))
                .then(|| AgentDetection::new(Agent::OpenHands, "PROMPT_COMMAND"))
        })
        .or_else(|| {
            lookup(vars, "EDITOR")
                .is_some_and(|val| val.to_ascii_lowercase().contains("devin"))
                .then(|| AgentDetection::new(Agent::Devin, "EDITOR"))
        })
}

fn lookup<'a>(vars: &'a [(&'a str, &'a str)], target: &str) -> Option<&'a str> {
    vars.iter()
        .rev()
        .find_map(|&(key, val)| (key == target).then_some(val))
}

fn is_non_empty(raw: &str) -> bool {
    !raw.trim().is_empty()
}

fn is_truthy(raw: &str) -> bool {
    let trimmed = raw.trim();
    !trimmed.is_empty()
        && !matches!(
            trimmed.to_ascii_lowercase().as_str(),
            "0" | "false" | "no" | "off"
        )
}

fn is_generic_truthy(raw: &str) -> bool {
    matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

fn parse_agent_name(raw: &str) -> Agent {
    let normalized = raw.trim().to_ascii_lowercase().replace('_', "-");
    match normalized.as_str() {
        "amazon-q" | "amazonq" => Agent::AmazonQ,
        "amp" => Agent::Amp,
        "antigravity" => Agent::Antigravity,
        "augment" => Agent::Augment,
        "claude" | "claude-code" | "claudecode" => Agent::ClaudeCode,
        "claude-cowork" => Agent::ClaudeCowork,
        "cline" => Agent::Cline,
        "codebuddy" => Agent::CodeBuddy,
        "codex" => Agent::Codex,
        "copilot" | "github-copilot" => Agent::Copilot,
        "crush" => Agent::Crush,
        "cursor" => Agent::Cursor,
        "devin" => Agent::Devin,
        "firebender" => Agent::Firebender,
        "gemini" | "gemini-cli" => Agent::Gemini,
        "goose" => Agent::Goose,
        "grok" => Agent::Grok,
        "iflow" => Agent::IFlow,
        "junie" => Agent::Junie,
        "kiro" => Agent::Kiro,
        "opencode" => Agent::OpenCode,
        "openhands" => Agent::OpenHands,
        "pi" => Agent::Pi,
        "qwen" | "qwen-code" => Agent::Qwen,
        "replit" => Agent::Replit,
        "roo" | "roo-code" => Agent::RooCode,
        "trae" => Agent::Trae,
        "vecli" => Agent::VeCli,
        "warp" | "oz" => Agent::Warp,
        _ => Agent::Custom(normalized),
    }
}
