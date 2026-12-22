//! Subprocess helpers for CLI integration tests.
//!
//! Agent shells and CI runners often set `CLICOLOR_FORCE`, `FORCE_COLOR`,
//! `COLORTERM`, `COLUMNS`, `GITHUB_ACTIONS`, or `CTL_CORE_*` layout defaults in
//! the ambient environment. [`cli_command`] and [`scrub_env`] remove those
//! variables before spawning a CLI binary so integration tests see a clean,
//! deterministic environment unless they explicitly opt a variable back in.

use std::env;
use std::ffi::OsStr;
use std::process::{Command, Output};

/// Environment variables removed by [`scrub_env`] and [`cli_command`].
///
/// Any additional inherited variable whose name starts with `CTL_CORE_`,
/// `CODEX_`, or `CURSOR_`, or ends with `_NO_AGENT_MODE`, is also removed at
/// call time.
pub const SCRUBBED_ENV_VARS: &[&str] = &[
    "CLICOLOR",
    "CLICOLOR_FORCE",
    "FORCE_COLOR",
    "NO_COLOR",
    "COLORTERM",
    "COLUMNS",
    "GITHUB_ACTIONS",
    "CTL_CORE_COLUMN_BUFFER",
    "CTL_CORE_RECORD_STYLE",
    "CTL_CORE_LIST_STYLE",
    "CTL_CORE_ROW_SEPARATION",
    "CTL_CORE_COLUMN_FLOOR",
    "CTL_CORE_TABLE_FIT",
    "CTL_CORE_JSON_LAYOUT",
    "AI_AGENT",
    "CLAUDECODE",
    "CLAUDE_CODE",
    "GEMINI_CLI",
    "ANTIGRAVITY_AGENT",
    "OPENCODE_CLIENT",
    "AGENT",
    "CTL_NO_AGENT_MODE",
];

/// Environment variables set by [`run_json_under_forced_color`] to simulate an
/// interactive colour-forcing shell (`CLICOLOR_FORCE=1`, `FORCE_COLOR=3`,
/// `COLORTERM=truecolor`).
pub const FORCED_COLOR_ENV: &[(&str, &str)] = &[
    ("CLICOLOR_FORCE", "1"),
    ("FORCE_COLOR", "3"),
    ("COLORTERM", "truecolor"),
];

/// Remove ambient colour, width, CI annotation, agent-shell, and `CTL_CORE_*`
/// variables from `command` so child binaries run in a deterministic
/// environment.
///
/// Set test-specific overrides after calling this helper.
pub fn scrub_env(command: &mut Command) -> &mut Command {
    for variable in SCRUBBED_ENV_VARS {
        command.env_remove(variable);
    }
    for (key, _) in env::vars_os() {
        if key.to_str().is_some_and(|name| {
            name.starts_with("CTL_CORE_")
                || name.starts_with("CODEX_")
                || name.starts_with("CURSOR_")
                || name.ends_with("_NO_AGENT_MODE")
        }) {
            command.env_remove(key);
        }
    }
    command
}

/// Build a [`Command`] for `program` with ambient colour, `COLUMNS`,
/// `GITHUB_ACTIONS`, and `CTL_CORE_*` environment variables scrubbed.
#[must_use]
pub fn cli_command(program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    let _ = scrub_env(&mut command);
    command
}

/// Assert that `bytes` contain no ANSI escape (`0x1b`) byte.
///
/// # Panics
///
/// Panics with the first `0x1b` byte offset and lossy text preview when an
/// escape byte is present.
#[track_caller]
pub fn assert_no_ansi_bytes(stream: &str, bytes: &[u8]) {
    if let Some(offset) = bytes.iter().position(|&byte| byte == 0x1b) {
        panic!(
            "{stream} contained an ANSI escape byte (0x1b) at offset {offset}: {:?}",
            String::from_utf8_lossy(bytes)
        );
    }
}

/// Run `command` with [`FORCED_COLOR_ENV`] (`CLICOLOR_FORCE=1`,
/// `FORCE_COLOR=3`, `COLORTERM=truecolor`) and assert that neither stdout nor
/// stderr contains an ANSI escape (`0x1b`) byte.
///
/// Build `command` with [`cli_command`] (or call [`scrub_env`]) before setting
/// command arguments and calling this helper so ambient overrides do not leak
/// into the child.
///
/// # Panics
///
/// Panics when spawning `command` fails or when stdout or stderr contains an
/// `0x1b` byte.
#[must_use]
#[track_caller]
pub fn run_json_under_forced_color(command: &mut Command) -> Output {
    let output = command
        .envs(FORCED_COLOR_ENV.iter().copied())
        .output()
        .unwrap_or_else(|error| panic!("spawn command under forced colour: {error}"));
    assert_no_ansi_bytes("stdout", &output.stdout);
    assert_no_ansi_bytes("stderr", &output.stderr);
    output
}
