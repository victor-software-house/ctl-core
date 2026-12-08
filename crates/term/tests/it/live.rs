//! Integration tests for [`LiveRegion`] in both in-place and append modes.

use ctl_term::ctl_text::anstyle::AnsiColor;
use ctl_term::ctl_text::{Line, Span, Style};
use ctl_term::{
    ColorDepth, ColorMode, CursorPosition, DetectOptions, Encoder, LiveRegion, Probe, RedrawMode,
    Terminal,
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
    let expected = "\u{1b}[?25lline 1\nline 2\n\r\u{1b}[2A\u{1b}[Jupdated\n\r\u{1b}[1A\u{1b}[J\u{1b}[32mdone\u{1b}[0m\n\u{1b}[?25h";
    assert_eq!(text, expected);
}

#[test]
fn wrapped_lines_rewind_by_physical_row_count() {
    let mut region = LiveRegion::new(Encoder::new(None)).with_columns(10);
    let mut out = Vec::new();

    assert_eq!(region.columns(), Some(10));
    region
        .redraw(
            &mut out,
            &[
                line("1234567890123456789012345"),
                line("1234567890"),
                line(""),
            ],
        )
        .expect("wrapped redraw succeeds");
    assert_eq!(region.drawn_lines(), 5);

    region
        .commit(&mut out, &[line("ok")])
        .expect("commit after wrapped redraw succeeds");
    assert_eq!(region.drawn_lines(), 0);

    let text = String::from_utf8(out).expect("valid utf-8");
    let expected =
        "\u{1b}[?25l1234567890123456789012345\n1234567890\n\n\r\u{1b}[5A\u{1b}[Jok\n\u{1b}[?25h";
    assert_eq!(text, expected);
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
    assert_eq!(text.matches('\x1b').count(), 0);
    assert_eq!(
        text.lines().collect::<Vec<_>>(),
        ["intro", "frame 1", "final"]
    );
    assert!(text.ends_with('\n'));
}

#[test]
fn clear_and_cursor_controls_are_idempotent() {
    let mut region = LiveRegion::new(Encoder::new(None));
    let mut out = Vec::new();

    region.clear(&mut out).expect("clear on empty frame");
    assert_eq!(out, b"");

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
    assert_eq!(text, "\u{1b}[?25la\nb\nc\n\r\u{1b}[3A\u{1b}[J\u{1b}[?25h");
}

#[test]
fn for_terminal_selects_mode_and_columns_from_probe() {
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
    let tty_region = LiveRegion::for_terminal(tty);
    let pipe_region = LiveRegion::for_terminal(pipe);
    assert_eq!(tty_region.mode(), RedrawMode::InPlace);
    assert_eq!(tty_region.columns(), Some(80));
    assert_eq!(pipe_region.mode(), RedrawMode::Append);
    assert_eq!(pipe_region.columns(), None);
}

#[test]
fn redraw_with_cursor_parks_native_cursor_rewinds_from_cursor_row_and_commits() {
    let mut region = LiveRegion::new(Encoder::new(None));
    let mut out = Vec::new();

    region
        .redraw_with_cursor(
            &mut out,
            &[line("head"), line("ab"), line("hint")],
            Some(CursorPosition::new(1, 2)),
        )
        .expect("first cursor frame");
    assert!(!region.is_cursor_hidden());
    assert_eq!(region.drawn_lines(), 3);

    region
        .redraw_with_cursor(
            &mut out,
            &[line("head"), line("abc"), line("warn"), line("hint")],
            Some(CursorPosition::new(1, 3)),
        )
        .expect("second frame with warning row");
    assert!(!region.is_cursor_hidden());
    assert_eq!(region.drawn_lines(), 4);

    region
        .commit(&mut out, &[line("done")])
        .expect("commit rewinds from cursor row");
    assert_eq!(region.drawn_lines(), 0);
    assert!(!region.is_cursor_hidden());

    let text = String::from_utf8(out).expect("valid utf-8");
    let expected = "\u{1b}[?25lhead\nab\nhint\n\u{1b}[2A\r\u{1b}[2C\u{1b}[?25h\u{1b}[?25l\r\u{1b}[1A\u{1b}[Jhead\nabc\nwarn\nhint\n\u{1b}[3A\r\u{1b}[3C\u{1b}[?25h\r\u{1b}[1A\u{1b}[Jdone\n";
    assert_eq!(text, expected);
}

#[test]
fn redraw_with_cursor_wraps_and_finish_advances_past_lower_rows() {
    let mut region = LiveRegion::new(Encoder::new(None)).with_columns(10);
    let mut out = Vec::new();

    region
        .redraw_with_cursor(
            &mut out,
            &[line("head"), line("1234567890123"), line("hint")],
            Some(CursorPosition::new(1, 13)),
        )
        .expect("wrapped cursor frame");
    assert_eq!(region.drawn_lines(), 4);

    region.finish(&mut out).expect("finish advances below hint");
    assert_eq!(region.drawn_lines(), 0);
    assert!(!region.is_cursor_hidden());

    let text = String::from_utf8(out).expect("valid utf-8");
    let expected =
        "\u{1b}[?25lhead\n1234567890123\nhint\n\u{1b}[2A\r\u{1b}[3C\u{1b}[?25h\u{1b}[2B\r";
    assert_eq!(text, expected);

    let mut append = LiveRegion::append(Encoder::new(None));
    let mut plain = Vec::new();
    append
        .redraw_with_cursor(
            &mut plain,
            &[line("a"), line("b")],
            Some(CursorPosition::new(1, 1)),
        )
        .expect("append ignores cursor");
    assert_eq!(plain.iter().filter(|&&b| b == 0x1b).count(), 0);
}
