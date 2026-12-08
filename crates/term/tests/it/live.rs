//! Integration tests for [`LiveRegion`] in both in-place and append modes.

use ctl_term::ctl_text::anstyle::AnsiColor;
use ctl_term::ctl_text::{Line, Span, Style};
use ctl_term::{
    ColorDepth, ColorMode, DetectOptions, Encoder, LiveRegion, Probe, RedrawMode, Terminal,
};

fn line(text: &str) -> Line {
    Line::from(Span::from(text))
}

#[test]
fn in_place_redraw_hides_cursor_rewinds_and_commits() {
    let encoder = Encoder::new(Some(ColorDepth::Ansi16));
    let mut region = LiveRegion::new(encoder);
    let mut out = Vec::new();

    assert_eq!(region.mode(), RedrawMode::InPlace);
    assert_eq!(region.drawn_lines(), 0);
    assert!(!region.is_cursor_hidden());

    let green = Style::new().fg_color(Some(AnsiColor::Green.into()));
    region
        .redraw(&mut out, &[line("line 1"), line("line 2")])
        .expect("first redraw succeeds");
    assert_eq!(region.drawn_lines(), 2);
    assert!(region.is_cursor_hidden());

    region
        .redraw(&mut out, &[line("updated")])
        .expect("second redraw succeeds");
    assert_eq!(region.drawn_lines(), 1);

    region
        .commit(&mut out, &[Line::from(Span::new("done", green))])
        .expect("commit succeeds");
    assert_eq!(region.drawn_lines(), 0);
    assert!(!region.is_cursor_hidden());

    let text = String::from_utf8(out).expect("valid utf-8 output");
    assert!(text.starts_with("\u{1b}[?25l"));
    assert!(text.contains("\r\u{1b}[2A\u{1b}[J"));
    assert!(text.contains("\r\u{1b}[1A\u{1b}[J"));
    assert!(text.contains("\u{1b}[32mdone\u{1b}[0m"));
    assert!(text.ends_with("\u{1b}[?25h"));
}

#[test]
fn append_mode_writes_no_cursor_control_escapes() {
    let encoder = Encoder::new(None);
    let mut region = LiveRegion::append(encoder);
    let mut out = Vec::new();

    assert_eq!(region.mode(), RedrawMode::Append);
    region
        .write_static(&mut out, &[line("intro")])
        .expect("write static succeeds");
    region
        .redraw(&mut out, &[line("frame 1")])
        .expect("redraw succeeds");
    region
        .commit(&mut out, &[line("final")])
        .expect("commit succeeds");
    region.finish(&mut out).expect("finish succeeds");

    let text = String::from_utf8(out).expect("valid utf-8 output");
    assert!(!text.contains('\x1b'));
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines, ["intro", "frame 1", "final"]);
    assert!(text.ends_with('\n'));
}

#[test]
fn clear_and_cursor_controls_are_idempotent() {
    let mut region = LiveRegion::new(Encoder::new(None));
    let mut out = Vec::new();

    region.clear(&mut out).expect("clear on empty frame");
    assert!(out.is_empty());

    region.hide_cursor(&mut out).expect("hide cursor");
    region.hide_cursor(&mut out).expect("hide cursor twice");
    region
        .redraw(&mut out, &[line("a"), line("b"), line("c")])
        .expect("redraw");
    region.clear(&mut out).expect("clear active frame");
    assert_eq!(region.drawn_lines(), 0);
    region.finish(&mut out).expect("finish restores cursor");
    assert!(!region.is_cursor_hidden());

    let text = String::from_utf8(out).expect("valid utf-8");
    assert_eq!(text.matches("\u{1b}[?25l").count(), 1);
    assert_eq!(text.matches("\u{1b}[?25h").count(), 1);
    assert!(text.contains("\r\u{1b}[3A\u{1b}[J"));
}

#[test]
fn for_terminal_selects_mode_from_attachment() {
    let env = |_: &str| None;
    let tty = Terminal::from_probe(
        Probe::terminal(Some(80)),
        ColorMode::Auto,
        DetectOptions::new(),
        &env,
    );
    let pipe = Terminal::from_probe(
        Probe::Redirected,
        ColorMode::Auto,
        DetectOptions::new(),
        &env,
    );
    assert_eq!(LiveRegion::for_terminal(tty).mode(), RedrawMode::InPlace);
    assert_eq!(LiveRegion::for_terminal(pipe).mode(), RedrawMode::Append);
}
