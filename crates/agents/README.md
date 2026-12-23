# ctl-agents

Zero-dependency coding-agent shell environment detection for Rust CLIs, libraries, and test harnesses.

## What it provides

- `Agent` and `AgentDetection`: typed identification of active coding-agent shells (`ClaudeCode`, `Codex`, `Cursor`, `Amp`, `Gemini`, `Antigravity`, `Copilot`, `OpenCode`, `Pi`, `Kiro`, and more) plus the exact signal name that fired, without retaining raw session tokens or values.
- `AgentMode`: `Auto`, `Always`, and `Never` policy with `CTL_NO_AGENT_MODE` and `<PREFIX>_NO_AGENT_MODE` opt-outs.
- Pure environment inspection (`detect_in_env`, `is_agent_in_env`) and process-environment helpers (`resolved_detect`, `resolved_is_agent`).
- `AGENT_ENV_VARS` and `is_scrubbed_env_key` so integration-test harnesses scrub agent variables from one source of truth.

## Example

```rust
use ctl_agents::{Agent, AgentDetection, TerminalAttachment, detect_in_env};

let env = [("CODEX_THREAD_ID", "thread_123")];
let hit = detect_in_env(&env, None, TerminalAttachment::NonInteractive);
assert_eq!(hit.as_ref().map(AgentDetection::agent), Some(&Agent::Codex));
assert_eq!(hit.as_ref().map(AgentDetection::signal), Some("CODEX_THREAD_ID"));

let human = [("CODEX_HOME", "/home/dev/.codex"), ("AGENT", "buildkite")];
assert_eq!(detect_in_env(&human, None, TerminalAttachment::Interactive), None);
```

## Features

This crate has no optional features and depends only on `std`.

## Documentation

API documentation lives on [docs.rs/ctl-agents](https://docs.rs/ctl-agents).

## License

MIT
