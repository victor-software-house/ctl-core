//! Real pseudo-terminal integration test exercising `PromptSession::stderr`,
//! `RawGuard`, `RawStdin`, escape probing, and in-place `LiveRegion` redraws.

use std::io::{Read as _, Write as _};
use std::process::Stdio;
use std::sync::{Arc, mpsc};
use std::time::Duration;
use std::{env, thread};

use ctl_core::color::ColorMode;
use ctl_core::prompt::{Choice, Confirm, PromptOptions, PromptSession, Select};
use pty_process::{Size, blocking};

const CHILD_ENV: &str = "CTL_CORE_PROMPT_PTY_CHILD";

#[test]
fn real_pty_runs_raw_stdin_select_and_confirm_on_stderr() {
    const CASE: &str = "real_pty_runs_raw_stdin_select_and_confirm_on_stderr";
    if env::var_os(CHILD_ENV).as_deref() == Some(CASE.as_ref()) {
        run_child_prompt();
        return;
    }

    let (pty, pts) = blocking::open().expect("open pty");
    pty.resize(Size::new(24, 72)).expect("resize pty");

    let exact = format!("prompt_pty::{CASE}");
    let mut command = blocking::Command::new(env::current_exe().expect("test binary"))
        .args(["--exact", &exact, "--nocapture", "--test-threads=1"])
        .env(CHILD_ENV, CASE)
        .env("TERM", "xterm-256color")
        .stdout(Stdio::piped());
    for name in [
        "CLICOLOR",
        "CLICOLOR_FORCE",
        "FORCE_COLOR",
        "NO_COLOR",
        "COLORTERM",
    ] {
        command = command.env_remove(name);
    }

    let mut child = command.spawn(pts).expect("spawn child on pty");
    let mut stdout_pipe = child.stdout.take().expect("piped stdout");

    let pty = Arc::new(pty);
    let (ready_tx, ready_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    let reader = Arc::clone(&pty);
    thread::spawn(move || {
        let mut seen = Vec::new();
        let mut buf = [0u8; 1024];
        let mut signalled_select = false;
        let mut signalled_confirm = false;
        while let Ok(read @ 1..) = (&*reader).read(&mut buf) {
            seen.extend_from_slice(&buf[..read]);
            let text = String::from_utf8_lossy(&seen);
            if !signalled_select && text.contains("Choose format") {
                signalled_select = true;
                let _ = ready_tx.send(1u8);
            }
            if !signalled_confirm && text.contains("Apply?") {
                signalled_confirm = true;
                let _ = ready_tx.send(2u8);
            }
        }
        let _ = done_tx.send(seen);
    });

    assert_eq!(
        ready_rx.recv_timeout(Duration::from_secs(10)),
        Ok(1),
        "select prompt appeared on PTY stderr"
    );
    (&*pty).write_all(b"\x1b[B\r").expect("send down + enter");
    (&*pty).flush().expect("flush pty");

    assert_eq!(
        ready_rx.recv_timeout(Duration::from_secs(10)),
        Ok(2),
        "confirm prompt appeared on PTY stderr"
    );
    (&*pty).write_all(b"\r").expect("send enter on confirm");
    (&*pty).flush().expect("flush pty");

    let status = child.wait().expect("wait child");
    assert!(status.success(), "child exited cleanly: {status}");

    let mut stdout_bytes = Vec::new();
    stdout_pipe
        .read_to_end(&mut stdout_bytes)
        .expect("read child stdout");
    let stdout_text = String::from_utf8(stdout_bytes).expect("utf-8 stdout");
    assert!(
        stdout_text.contains("RESULT:yaml:true"),
        "stdout holds clean result: {stdout_text:?}"
    );
    assert!(
        !stdout_text.contains('\x1b'),
        "stdout never receives prompt ANSI bytes"
    );

    let stderr_bytes = done_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("collect PTY stderr");
    let stderr_text = String::from_utf8_lossy(&stderr_bytes);
    assert!(stderr_text.contains("\u{1b}[?25l"), "hides cursor");
    assert!(stderr_text.contains("\u{1b}[?25h"), "restores cursor");
    assert!(stderr_text.contains('✔'), "draws completed step marker");
}

#[expect(
    clippy::print_stdout,
    reason = "child writes machine result marker to piped stdout while prompts render to PTY stderr"
)]
#[expect(
    clippy::expect_used,
    reason = "child test helper fails the PTY scenario directly on prompt errors"
)]
fn run_child_prompt() {
    let options = PromptOptions::new().color(ColorMode::Always).width(68);
    let mut session = PromptSession::stderr(options).expect("open interactive PTY session");
    session.intro("demo", Some("v1.0")).expect("intro");
    let fmt = session
        .ask(Select::new(
            "Choose format",
            vec![Choice::new("toml", "TOML"), Choice::new("yaml", "YAML")],
        ))
        .expect("select format");
    let apply = session
        .ask(Confirm::new("Apply?").default_yes())
        .expect("confirm apply");
    session.outro("Done").expect("outro");
    println!("RESULT:{fmt}:{apply}");
}
