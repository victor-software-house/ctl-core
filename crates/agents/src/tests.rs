use rstest::rstest;

use crate::{
    AGENT_ENV_VARS, Agent, AgentDetection, AgentMode, DEFAULT_DISABLE_AGENT_MODE_ENV,
    TerminalAttachment, detect_in_env, is_agent_in_env, is_scrubbed_env_key, resolved_is_agent,
};

#[rstest]
#[case::claude_code(&[("CLAUDECODE", "1")], Some((Agent::ClaudeCode, "CLAUDECODE")))]
#[case::claude_cowork(&[("CLAUDE_CODE_IS_COWORK", "1"), ("CLAUDECODE", "1")], Some((Agent::ClaudeCowork, "CLAUDE_CODE_IS_COWORK")))]
#[case::amp(&[("AMP_CURRENT_THREAD_ID", "T-123")], Some((Agent::Amp, "AMP_CURRENT_THREAD_ID")))]
#[case::codex_thread(&[("CODEX_THREAD_ID", "thread_1")], Some((Agent::Codex, "CODEX_THREAD_ID")))]
#[case::cursor_agent(&[("CURSOR_AGENT", "1")], Some((Agent::Cursor, "CURSOR_AGENT")))]
#[case::cursor_host_role(&[("CURSOR_EXTENSION_HOST_ROLE", "agent-exec")], Some((Agent::Cursor, "CURSOR_EXTENSION_HOST_ROLE")))]
#[case::cursor_trace_plus_pager(
    &[("CURSOR_TRACE_ID", "trace-1"), ("PAGER", "head -n 10000 | cat")],
    Some((Agent::Cursor, "CURSOR_TRACE_ID+PAGER"))
)]
#[case::copilot_session(&[("COPILOT_AGENT_SESSION_ID", "s1")], Some((Agent::Copilot, "COPILOT_AGENT_SESSION_ID")))]
#[case::gemini(&[("GEMINI_CLI", "1")], Some((Agent::Gemini, "GEMINI_CLI")))]
#[case::antigravity(&[("ANTIGRAVITY_AGENT", "1")], Some((Agent::Antigravity, "ANTIGRAVITY_AGENT")))]
#[case::opencode(&[("OPENCODE_CLIENT", "cli")], Some((Agent::OpenCode, "OPENCODE_CLIENT")))]
#[case::cline(&[("CLINE_TASK_ID", "task-1")], Some((Agent::Cline, "CLINE_TASK_ID")))]
#[case::roo_code(&[("ROO_CODE_TASK_ID", "roo-1")], Some((Agent::RooCode, "ROO_CODE_TASK_ID")))]
#[case::goose(&[("GOOSE_TERMINAL", "1")], Some((Agent::Goose, "GOOSE_TERMINAL")))]
#[case::pi(&[("PI_CODING_AGENT", "1")], Some((Agent::Pi, "PI_CODING_AGENT")))]
#[case::augment(&[("AUGMENT_AGENT", "1")], Some((Agent::Augment, "AUGMENT_AGENT")))]
#[case::kiro_context(
    &[("AGENT_CONTEXT_OUT", "/tmp/c"), ("AGENT_DISPLAY_OUT", "/tmp/d")],
    Some((Agent::Kiro, "AGENT_CONTEXT_OUT+AGENT_DISPLAY_OUT"))
)]
#[case::replit(
    &[("REPLIT_MODE", "assistant"), ("REPL_ID", "repl-1")],
    Some((Agent::Replit, "REPLIT_MODE+REPL_ID"))
)]
#[case::amazon_q(&[("AWS_EXECUTION_ENV", "AmazonQ-For-CLI")], Some((Agent::AmazonQ, "AWS_EXECUTION_ENV")))]
#[case::openhands(&[("PS1", "###PS1JSON###")], Some((Agent::OpenHands, "PS1")))]
#[case::warp(&[("OZ_RUN_ID", "run-1")], Some((Agent::Warp, "OZ_RUN_ID")))]
#[case::ai_agent_named(&[("AI_AGENT", "claude-code")], Some((Agent::ClaudeCode, "AI_AGENT")))]
#[case::ai_agent_custom(&[("AI_AGENT", "my-custom-bot")], Some((Agent::Custom("my-custom-bot".to_owned()), "AI_AGENT")))]
#[case::ai_agent_generic_defers_to_specific(
    &[("AI_AGENT", "1"), ("CODEX_THREAD_ID", "thread_9")],
    Some((Agent::Codex, "CODEX_THREAD_ID"))
)]
#[case::ai_agent_generic_fallback(
    &[("AI_AGENT", "true")],
    Some((Agent::Custom("ai-agent".to_owned()), "AI_AGENT"))
)]
fn detects_active_agent_signals(
    #[case] vars: &[(&str, &str)],
    #[case] expected: Option<(Agent, &'static str)>,
) {
    let actual = detect_in_env(vars, None, TerminalAttachment::NonInteractive)
        .map(|hit| (hit.agent().clone(), hit.signal()));
    assert_eq!(actual, expected);
}

#[rstest]
#[case::empty(&[], None, TerminalAttachment::NonInteractive)]
#[case::bare_agent_ci(&[("AGENT", "1")], None, TerminalAttachment::NonInteractive)]
#[case::bare_agent_runner(&[("AGENT", "buildkite-runner")], None, TerminalAttachment::NonInteractive)]
#[case::codex_home_profile(&[("CODEX_HOME", "/home/dev/.codex")], None, TerminalAttachment::NonInteractive)]
#[case::cursor_trace_human_terminal(&[("CURSOR_TRACE_ID", "trace-1")], None, TerminalAttachment::Interactive)]
#[case::copilot_config_vars(
    &[("COPILOT_MODEL", "gpt-5"), ("COPILOT_ALLOW_ALL", "1"), ("COPILOT_GITHUB_TOKEN", "tok")],
    None,
    TerminalAttachment::NonInteractive
)]
#[case::falsy_ai_agent(&[("AI_AGENT", "0")], None, TerminalAttachment::NonInteractive)]
#[case::falsy_claudecode(&[("CLAUDECODE", "false")], None, TerminalAttachment::NonInteractive)]
#[case::kiro_interactive_tty(&[("TERM_PROGRAM", "kiro")], None, TerminalAttachment::Interactive)]
#[case::replit_without_repl_id(&[("REPLIT_MODE", "assistant")], None, TerminalAttachment::NonInteractive)]
#[case::global_opt_out(&[("CLAUDECODE", "1"), (DEFAULT_DISABLE_AGENT_MODE_ENV, "1")], None, TerminalAttachment::NonInteractive)]
#[case::prefixed_opt_out(&[("CLAUDECODE", "1"), ("TOY_NO_AGENT_MODE", "true")], Some("TOY"), TerminalAttachment::NonInteractive)]
fn ignores_false_positives_and_opt_outs(
    #[case] vars: &[(&str, &str)],
    #[case] prefix: Option<&str>,
    #[case] attachment: TerminalAttachment,
) {
    assert_eq!(detect_in_env(vars, prefix, attachment), None);
}

#[test]
fn kiro_term_program_fires_only_when_not_a_tty() {
    let vars = [("TERM_PROGRAM", "kiro")];
    assert_eq!(
        detect_in_env(&vars, None, TerminalAttachment::Interactive),
        None
    );
    let non_tty = detect_in_env(&vars, None, TerminalAttachment::NonInteractive);
    assert_eq!(
        non_tty.as_ref().map(AgentDetection::agent),
        Some(&Agent::Kiro)
    );
    assert_eq!(
        non_tty.as_ref().map(AgentDetection::signal),
        Some("TERM_PROGRAM")
    );
}

#[test]
fn agent_mode_variants_behave_as_declared() {
    assert!(AgentMode::Always.resolved_active(None));
    assert!(!AgentMode::Never.resolved_active(None));
    assert_eq!(AgentMode::Auto.resolved_active(None), resolved_is_agent());
    assert!(is_agent_in_env(&[("PI_CODING_AGENT", "1")], None));
}

#[test]
fn scrubbed_keys_cover_signals_and_opt_outs() {
    assert!(is_scrubbed_env_key(DEFAULT_DISABLE_AGENT_MODE_ENV));
    assert!(is_scrubbed_env_key("QCTL_NO_AGENT_MODE"));
    assert!(is_scrubbed_env_key("CODEX_THREAD_ID"));
    assert!(!is_scrubbed_env_key("CODEX_HOME"));
    assert!(!is_scrubbed_env_key("AGENT"));
    assert!(AGENT_ENV_VARS.contains(&"CLAUDECODE"));
}
