//! Login and running shell detection from `$SHELL` and the parent process.
//!
//! Used to suggest a concrete shell when a user runs `<bin> completion`
//! without naming one. Detection is best-effort and never fails a run: an
//! unknown or unavailable shell yields `None`.

use std::env;
#[cfg(target_os = "linux")]
use std::fs;
#[cfg(unix)]
use std::os::unix::process as unix_process;
use std::path::Path;
#[cfg(all(unix, not(target_os = "linux")))]
use std::process::{Command, Stdio};

use super::Shell;

/// Identify a supported [`Shell`] from a shell executable path or process name.
///
/// Accepts Unix and Windows path separators, login-shell argv0 prefixes such as
/// `-zsh`, `.exe` suffixes, ASCII case variations, and versioned binary names
/// such as `zsh-5.9` or `bash-5.2.37`. Unrelated hyphenated names such as
/// `bash-completion` return `None`.
pub(super) fn from_path(path: &Path) -> Option<Shell> {
    let raw = path.to_str()?;
    let segment = raw.rsplit(['/', '\\']).find(|part| !part.is_empty())?;
    let stripped = segment.trim_prefix('-');
    let lowered = stripped.to_ascii_lowercase();
    let without_ext = lowered.strip_suffix(".exe").unwrap_or(&lowered);
    let base = match without_ext.split_once('-') {
        Some((head, tail))
            if tail
                .bytes()
                .next()
                .is_some_and(|byte| byte.is_ascii_digit()) =>
        {
            head
        }
        _ => without_ext,
    };
    match base {
        "bash" => Some(Shell::Bash),
        "zsh" => Some(Shell::Zsh),
        "fish" => Some(Shell::Fish),
        "powershell" | "pwsh" => Some(Shell::PowerShell),
        "elvish" => Some(Shell::Elvish),
        _ => None,
    }
}

/// Detect the user's configured login shell from the `SHELL` environment
/// variable.
pub(super) fn resolved_login() -> Option<Shell> {
    env::var_os("SHELL").and_then(|value| from_path(Path::new(&value)))
}

/// Detect the shell that spawned the current process from its parent process.
#[cfg(target_os = "linux")]
pub(super) fn resolved_running() -> Option<Shell> {
    let ppid = unix_process::parent_id();
    if let Ok(comm) = fs::read_to_string(format!("/proc/{ppid}/comm"))
        && let Some(shell) = from_path(Path::new(comm.trim()))
    {
        return Some(shell);
    }
    fs::read_link(format!("/proc/{ppid}/exe"))
        .ok()
        .and_then(|exe| from_path(&exe))
}

/// Detect the shell that spawned the current process from its parent process.
#[cfg(all(unix, not(target_os = "linux")))]
pub(super) fn resolved_running() -> Option<Shell> {
    let ppid = unix_process::parent_id().to_string();
    let output = Command::new("/bin/ps")
        .args(["-p", &ppid, "-o", "ucomm="])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .or_else(|_| {
            Command::new("ps")
                .args(["-p", &ppid, "-o", "ucomm="])
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output()
        })
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let name = String::from_utf8(output.stdout).ok()?;
    from_path(Path::new(name.trim()))
}

/// Detect the shell that spawned the current process from its parent process.
#[cfg(not(unix))]
pub(super) const fn resolved_running() -> Option<Shell> {
    None
}
