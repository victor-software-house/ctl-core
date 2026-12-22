use rstest::rstest;

use super::{AgentMode, DEFAULT_DISABLE_AGENT_MODE_ENV, is_agent_in_env, resolved_is_agent};

#[rstest]
#[case::empty(&[], None, false)]
#[case::ai_agent(&[("AI_AGENT", "1")], None, true)]
#[case::claudecode(&[("CLAUDECODE", "true")], None, true)]
#[case::codex_prefix(&[("CODEX_SANDBOX", "seatbelt")], None, true)]
#[case::codex_empty_ignored(&[("CODEX_SANDBOX", "   ")], None, false)]
#[case::cursor_prefix(&[("CURSOR_TRACE_ID", "abc")], None, true)]
#[case::antigravity(&[("ANTIGRAVITY_AGENT", "1")], None, true)]
#[case::falsy_zero(&[("AI_AGENT", "0"), ("AGENT", "false")], None, false)]
#[case::falsy_words(&[("AI_AGENT", "no"), ("CLAUDE_CODE", "off"), ("AGENT", "")], None, false)]
#[case::global_opt_out(&[("AI_AGENT", "1"), (DEFAULT_DISABLE_AGENT_MODE_ENV, "1")], None, false)]
#[case::prefixed_opt_out(&[("CLAUDECODE", "1"), ("TOY_NO_AGENT_MODE", "true")], Some("TOY"), false)]
#[case::empty_prefix_ignored(&[("CLAUDECODE", "1"), ("_NO_AGENT_MODE", "1")], Some(""), true)]
#[case::opt_out_false_keeps_agent(&[("AI_AGENT", "1"), (DEFAULT_DISABLE_AGENT_MODE_ENV, "0")], None, true)]
fn is_agent_in_env_handles_signals_and_opt_outs(
    #[case] vars: &[(&str, &str)],
    #[case] prefix: Option<&str>,
    #[case] expected: bool,
) {
    assert_eq!(is_agent_in_env(vars, prefix), expected);
}

#[test]
fn agent_mode_always_never_and_auto_resolve_cleanly() {
    assert!(AgentMode::Always.resolved_active(None));
    assert!(!AgentMode::Never.resolved_active(None));
    assert_eq!(AgentMode::Auto.resolved_active(None), resolved_is_agent());
}
