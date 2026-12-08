//! Integration tests for narrow/short terminal ergonomics, colour-independent
//! focus indicators, readline/Option word editing, and viewport clamping in
//! `ctl_core::prompt`.

use std::io::Cursor;

use ctl_core::color::ColorMode;
use ctl_core::prompt::{Choice, Confirm, Input, MultiSelect, PromptOptions, PromptSession, Select};
use ctl_core::term::{ColorMode as TermColor, DetectOptions, Probe, Terminal};

fn test_terminal(mode: TermColor, width: u16) -> Terminal {
    let env = |_: &str| None;
    Terminal::from_probe(
        Probe::terminal(Some(width)),
        mode,
        DetectOptions::new().width(width),
        &env,
    )
}

fn pipe_terminal(mode: TermColor, width: u16) -> Terminal {
    let env = |_: &str| None;
    Terminal::from_probe(
        Probe::Redirected,
        mode,
        DetectOptions::new().width(width),
        &env,
    )
}

fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' && chars.peek() == Some(&'[') {
            let _ = chars.next();
            for next in chars.by_ref() {
                if ('@'..='~').contains(&next) {
                    break;
                }
            }
        } else if ch != '\r' {
            out.push(ch);
        }
    }
    out
}

#[test]
fn narrow_terminal_preserves_rail_across_headers_warnings_hints_labels_and_summaries() {
    let mut keys = Vec::new();
    keys.extend_from_slice(b"\r");
    keys.extend_from_slice(b"\r \r");
    keys.extend_from_slice(b"\r");
    keys.extend_from_slice(b"a\r");

    let terminal = test_terminal(TermColor::Never, 28);
    let options = PromptOptions::new().color(ColorMode::Never).width(28);
    let mut session = PromptSession::with_io(Cursor::new(keys), Vec::new(), terminal, options);

    let picked = session
        .ask(Select::new(
            "Select the primary distribution channel",
            vec![Choice::new(
                "long",
                "extremely-long-channel-identifier-that-clips",
            )],
        ))
        .expect("narrow select");
    assert_eq!(picked, "long");

    let multi = session
        .ask(
            MultiSelect::new(
                "Pick release verification checks",
                vec![Choice::new("a", "first-check-with-long-name")],
            )
            .min_selected(1),
        )
        .expect("narrow multiselect");
    assert_eq!(multi, ["a"]);

    let confirmed = session
        .ask(
            Confirm::new("Proceed with publication?")
                .labels("Publish to public registry", "Keep draft unpublished"),
        )
        .expect("narrow confirm");
    assert!(confirmed, "narrow confirm must submit default choice");
    let typed = session
        .ask(
            Input::new("Choose the target release branch name")
                .initial("release/very-long-branch-name-for-wrapping-"),
        )
        .expect("narrow input");
    assert_eq!(typed, "release/very-long-branch-name-for-wrapping-a");

    let output = String::from_utf8(session.into_writer()).expect("valid utf-8");
    let plain = strip_ansi(&output);
    let lines: Vec<&str> = plain.lines().collect();
    assert_eq!(
        &lines[..4],
        [
            "◆  Select the primary",
            "│  distribution channel",
            "│  ● extremely-long-channel…",
            "└  ↑↓ move · ⏎ select",
        ]
    );
    let warnings: Vec<&str> = lines
        .iter()
        .copied()
        .filter(|line| line.starts_with("│  !  "))
        .collect();
    assert_eq!(warnings, ["│  !  select at least 1 item"]);
    let stacked_confirm: Vec<&str> = lines
        .iter()
        .copied()
        .filter(|line| line.contains("Publish to public registry") || line.contains("Keep draft"))
        .collect();
    assert_eq!(
        stacked_confirm,
        [
            "│  ● Publish to public registry",
            "│  ○ Keep draft unpublished",
        ]
    );
    let tail_start = lines.len().saturating_sub(5);
    assert_eq!(
        &lines[tail_start..],
        [
            "✔  Choose the target release",
            "│  branch name",
            "│  release/very-long-branch-",
            "│  name-for-wrapping-a",
            "│",
        ]
    );
    assert_eq!(
        output
            .matches("\u{1b}[?2026h\u{1b}[?25l\r\u{1b}[J│  ‹nch-name-for-wrapping-a\n")
            .count(),
        1
    );
}

#[test]
fn multiselect_shows_color_independent_focus_pointer_and_ctrl_p_n_navigation() {
    let keys = b"\x0e \x10\r".to_vec();
    let terminal = pipe_terminal(TermColor::Never, 60);
    let options = PromptOptions::new().color(ColorMode::Never).width(60);
    let mut session = PromptSession::with_io(Cursor::new(keys), Vec::new(), terminal, options);

    let selected = session
        .ask(MultiSelect::new(
            "Targets",
            vec![Choice::new("a", "alpha"), Choice::new("b", "beta")],
        ))
        .expect("multiselect submits");
    assert_eq!(selected, ["b"]);

    let output = String::from_utf8(session.into_writer()).expect("valid utf-8");
    let rows: Vec<&str> = output
        .lines()
        .filter(|line| line.starts_with("│  › ") || line.starts_with("│    "))
        .collect();
    assert_eq!(
        rows,
        [
            "│  › □ alpha",
            "│    □ beta",
            "│    □ alpha",
            "│  › □ beta",
            "│    □ alpha",
            "│  › ■ beta",
            "│  › □ alpha",
            "│    ■ beta",
        ]
    );
}

#[test]
fn input_supports_readline_word_editing_and_distinguishes_default_from_placeholder() {
    let mut keys = Vec::new();
    keys.extend_from_slice(b"\x1b[200~one two\r\n three four\x1b[201~");
    keys.extend_from_slice(b"\x1b[1;3D\x1b\x7f");
    keys.extend_from_slice(b"\x01\x1bf\x1bd");
    keys.extend_from_slice(b"\x06\x02\x04");
    keys.extend_from_slice(b"\x05\x1bb\x0b");
    keys.extend_from_slice(b"keep drop end\x01\x1b[1;3C\x1b[1;3C\x06\x15");
    keys.extend_from_slice(b"\r");
    keys.extend_from_slice(b"\r");
    keys.extend_from_slice(b"\r");

    let terminal = pipe_terminal(TermColor::Never, 72);
    let options = PromptOptions::new().color(ColorMode::Never).width(72);
    let mut session = PromptSession::with_io(Cursor::new(keys), Vec::new(), terminal, options);

    let edited = session
        .ask(Input::new("Edited"))
        .expect("readline input succeeds");
    assert_eq!(edited, "end");

    let default_only = session
        .ask(Input::new("Branch").default_text("main"))
        .expect("default-only input succeeds");
    assert_eq!(default_only, "main");

    let with_placeholder = session
        .ask(
            Input::new("Tag")
                .placeholder("e.g. v1.0.0")
                .default_text("v0.1.0"),
        )
        .expect("placeholder+default input succeeds");
    assert_eq!(with_placeholder, "v0.1.0");

    let output = String::from_utf8(session.into_writer()).expect("valid utf-8");
    let mut footers: Vec<&str> = output
        .lines()
        .filter(|line| line.starts_with("└  "))
        .collect();
    footers.dedup();
    assert_eq!(
        footers,
        ["└  ⏎ confirm", "└  ⏎ use default", "└  ⏎ default: v0.1.0",]
    );
}

#[test]
fn options_height_clamps_visible_rows_for_short_viewports() {
    let terminal = pipe_terminal(TermColor::Never, 60);
    let options = PromptOptions::new()
        .color(ColorMode::Never)
        .width(60)
        .height(8);
    let mut session =
        PromptSession::with_io(Cursor::new(b"\r".to_vec()), Vec::new(), terminal, options);

    let choices: Vec<Choice<usize>> = (0..10)
        .map(|index| Choice::new(index, format!("item-{index}")))
        .collect();
    let picked = session
        .ask(Select::new("Short pane", choices))
        .expect("clamped select succeeds");
    assert_eq!(picked, 0);

    let output = String::from_utf8(session.into_writer()).expect("valid utf-8");
    let overflow: Vec<&str> = output
        .lines()
        .filter(|line| line.ends_with(" more"))
        .collect();
    assert_eq!(overflow, ["│  ↓ 7 more"]);
}

#[test]
fn bracketed_paste_redraws_input_once_and_is_ignored_by_confirm() {
    let mut keys = Vec::new();
    keys.extend_from_slice(b"\x1b[200~0123456789012345678901234567890123456789\r\n\x1b[201~\r");
    keys.extend_from_slice(b"\x1b[200~n\x1b[201~\r");

    let terminal = test_terminal(TermColor::Never, 72);
    let options = PromptOptions::new().color(ColorMode::Never).width(72);
    let mut session = PromptSession::with_io(Cursor::new(keys), Vec::new(), terminal, options);

    let pasted = session
        .ask(Input::new("Paste"))
        .expect("pasted input succeeds");
    assert_eq!(pasted, "0123456789012345678901234567890123456789");

    let confirmed = session
        .ask(Confirm::new("Continue").default_yes())
        .expect("confirm ignores pasted text");
    assert!(confirmed, "confirm must ignore pasted text");

    let output = String::from_utf8(session.into_writer()).expect("valid utf-8");
    assert_eq!(output.matches("\u{1b}[?2026h").count(), 5);
}
