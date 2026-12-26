//! Real pseudo-terminal integration test exercising `PromptSession::stderr`,
//! `RawGuard`, `RawStdin`, escape probing, and in-place `LiveRegion` redraws.

use std::io::{Read as _, Write as _};
use std::process::Stdio;
use std::sync::{Arc, mpsc};
use std::time::Duration;
use std::{env, thread};

use ctl_core::color::ColorMode;
use ctl_core::prompt::{Choice, Confirm, Input, PromptOptions, PromptSession, Select};
use pty_process::blocking::Command as PtyCommand;
use pty_process::{Size, blocking};

const CHILD_ENV: &str = "CTL_CORE_PROMPT_PTY_CHILD";

#[test]
fn real_pty_runs_raw_stdin_select_and_confirm_on_stderr() {
    const CASE: &str = "real_pty_runs_raw_stdin_select_and_confirm_on_stderr";
    if env::var_os(CHILD_ENV).as_deref() == Some(CASE.as_ref()) {
        run_child_prompt();
        return;
    }

    let (controller, replica) = blocking::open().expect("open pty");
    controller.resize(Size::new(24, 72)).expect("resize pty");

    let exact = format!("prompt_pty::{CASE}");
    let mut command = PtyCommand::new(env::current_exe().expect("test binary"))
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

    let mut child = command.spawn(replica).expect("spawn child on pty");
    let mut stdout_pipe = child.stdout.take().expect("piped stdout");

    let controller = Arc::new(controller);
    let (ready_tx, ready_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    let reader = Arc::clone(&controller);
    thread::spawn(move || {
        let mut seen = Vec::new();
        let mut buf = [0u8; 1024];
        let mut step = 0u8;
        while let Ok(read @ 1..) = (&*reader).read(&mut buf) {
            seen.extend_from_slice(&buf[..read]);
            let text = String::from_utf8_lossy(&seen);
            if step == 0 && text.contains("Choose format") {
                step = 1;
                let _ = ready_tx.send(1u8);
            }
            if step == 1 && text.contains("Package name") {
                step = 2;
                let _ = ready_tx.send(2u8);
            }
            if step == 2 && text.contains("Apply?") {
                step = 3;
                let _ = ready_tx.send(3u8);
            }
        }
        let _ = done_tx.send(seen);
    });

    let send_step = |expected: u8, input: &[u8]| {
        assert_eq!(ready_rx.recv_timeout(Duration::from_secs(10)), Ok(expected));
        (&*controller).write_all(input).expect("send keys to pty");
        (&*controller).flush().expect("flush pty");
    };
    send_step(1, b"\x1b[B\r");
    send_step(2, b"verx\x7f\r");
    send_step(3, b"\r");

    let status = child.wait().expect("wait child");
    assert!(status.success(), "child exited cleanly: {status}");

    let mut stdout_bytes = Vec::new();
    stdout_pipe
        .read_to_end(&mut stdout_bytes)
        .expect("read child stdout");
    let stdout_text = String::from_utf8(stdout_bytes).expect("utf-8 stdout");
    let result_lines: Vec<&str> = stdout_text
        .lines()
        .filter(|line| line.starts_with("RESULT:"))
        .collect();
    assert_eq!(result_lines, ["RESULT:yaml:ver:true"]);
    assert_eq!(stdout_text.matches('\x1b').count(), 0);

    let stderr_bytes = done_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("collect PTY stderr");
    let stderr_text = String::from_utf8_lossy(&stderr_bytes);
    let after_input_header = stderr_text
        .split_once("Package name")
        .map_or("", |(_, tail)| tail);
    let summary = (
        stderr_text.matches("\u{1b}[?25l").count() >= 3,
        stderr_text
            .matches("\u{1b}[2A\r\u{1b}[3C\u{1b}[?25h")
            .count(),
        after_input_header.matches("\u{1b}[7m").count(),
        stderr_text.matches('✔').count(),
        stderr_text.matches("\u{1b}[?2004h").count(),
        stderr_text.matches("\u{1b}[?2004l").count(),
        stderr_text.contains("\u{1b}[?2026h"),
    );
    assert_eq!(summary, (true, 1, 0, 4, 3, 3, true));
}

#[test]
fn real_pty_handles_bracketed_paste_word_editing_and_live_resize() {
    const CASE: &str = "real_pty_handles_bracketed_paste_word_editing_and_live_resize";
    if env::var_os(CHILD_ENV).as_deref() == Some(CASE.as_ref()) {
        run_child_resize_and_paste();
        return;
    }

    let (controller, replica) = blocking::open().expect("open pty");
    controller.resize(Size::new(9, 44)).expect("resize pty");

    let exact = format!("prompt_pty::{CASE}");
    let mut command = PtyCommand::new(env::current_exe().expect("test binary"))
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

    let mut child = command.spawn(replica).expect("spawn child on pty");
    let mut stdout_pipe = child.stdout.take().expect("piped stdout");

    let controller = Arc::new(controller);
    let (ready_tx, ready_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    let reader = Arc::clone(&controller);
    thread::spawn(move || {
        let mut seen = Vec::new();
        let mut buf = [0u8; 1024];
        let mut step = 0u8;
        while let Ok(read @ 1..) = (&*reader).read(&mut buf) {
            seen.extend_from_slice(&buf[..read]);
            let text = String::from_utf8_lossy(&seen);
            if step == 0 && text.contains("Choose crate") {
                step = 1;
                let _ = ready_tx.send(1u8);
            }
            if step == 1 && text.contains("Release note") {
                step = 2;
                let _ = ready_tx.send(2u8);
            }
        }
        let _ = done_tx.send(seen);
    });

    assert_eq!(ready_rx.recv_timeout(Duration::from_secs(10)), Ok(1u8));
    controller
        .resize(Size::new(16, 32))
        .expect("resize pty mid-prompt");
    (&*controller)
        .write_all(b"\x1b[B\r")
        .expect("send select keys");
    (&*controller).flush().expect("flush select keys");

    assert_eq!(ready_rx.recv_timeout(Duration::from_secs(10)), Ok(2u8));
    (&*controller)
        .write_all(b"\x1b[200~alpha beta\n\x1b[201~\x1b\x7fgamma\x1bbdelta \r")
        .expect("send pasted and option-edited input");
    (&*controller).flush().expect("flush input keys");

    let status = child.wait().expect("wait child");
    assert!(status.success(), "child exited cleanly: {status}");

    let mut stdout_bytes = Vec::new();
    stdout_pipe
        .read_to_end(&mut stdout_bytes)
        .expect("read child stdout");
    let stdout_text = String::from_utf8(stdout_bytes).expect("utf-8 stdout");
    let result_lines: Vec<&str> = stdout_text
        .lines()
        .filter(|line| line.starts_with("RESULT:"))
        .collect();
    assert_eq!(result_lines, ["RESULT:item-1:alpha delta gamma"]);
    assert_eq!(stdout_text.matches('\x1b').count(), 0);

    let stderr_bytes = done_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("collect PTY stderr");
    let stderr_text = String::from_utf8_lossy(&stderr_bytes);
    let summary = (
        stderr_text.matches("↓ 6 more").count() >= 1,
        stderr_text.matches("↓ 2 more").count() >= 1,
        stderr_text.matches("\u{1b}[?2004h").count(),
        stderr_text.matches("\u{1b}[?2004l").count(),
        stderr_text.matches("\u{1b}[?2026h").count() >= 2,
        stderr_text.matches("\u{1b}[?2026l").count() >= 2,
    );
    assert_eq!(summary, (true, true, 2, 2, true, true));
}

#[expect(
    clippy::print_stdout,
    reason = "child writes machine result marker to piped stdout while prompts render to PTY stderr"
)]
#[expect(
    clippy::expect_used,
    reason = "child test helper fails the PTY scenario directly on prompt errors"
)]
fn run_child_resize_and_paste() {
    let options = PromptOptions::new().color(ColorMode::Always);
    let mut session = PromptSession::stderr(options).expect("open interactive PTY session");
    let choices: Vec<Choice<String>> = (0..10)
        .map(|index| Choice::new(format!("item-{index}"), format!("item-{index}")))
        .collect();
    let picked = session
        .ask(Select::new("Choose crate", choices))
        .expect("select crate");
    let note = session
        .ask(Input::new("Release note").placeholder("summary"))
        .expect("input release note");
    println!();
    println!("RESULT:{picked}:{note}");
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
    let name = session
        .ask(Input::new("Package name").placeholder("demo"))
        .expect("input name");
    let apply = session
        .ask(Confirm::new("Apply?").default_yes())
        .expect("confirm apply");
    session.outro("Done").expect("outro");
    println!();
    println!("RESULT:{fmt}:{name}:{apply}");
}
