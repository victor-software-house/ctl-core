//! The hyperlink decision per stream, and the OSC 8 sequences the encoder
//! writes around a linked span.

use ctl_term::{ColorDepth, ColorMode, DetectOptions, Encoder, Hyperlinks, Probe, Terminal};
use ctl_text::anstyle::{AnsiColor, Effects};
use ctl_text::{Context, Line, Link, Renderable, Span, Style, Text};
use rstest::rstest;

use crate::common::{ESC, PIPE, TERMINAL, console, fg, red, terminal};

const URL: &str = "https://example.test/releases/tag/pkg@1.2.3";
const OPEN: &str = "\u{1b}]8;;https://example.test/releases/tag/pkg@1.2.3\u{1b}\\";
const CLOSE: &str = "\u{1b}]8;;\u{1b}\\";

#[expect(
    clippy::panic,
    reason = "test fixture helper panics on invalid static URL"
)]
fn link() -> Link {
    match Link::new(URL) {
        Ok(link) => link,
        Err(error) => panic!("{error}"),
    }
}

fn encode(hyperlinks: Hyperlinks, depth: Option<ColorDepth>, lines: &[Line]) -> String {
    Encoder::new(depth).hyperlinks(hyperlinks).encode(lines)
}

/// Whether a stream with `variables` set shows links.
fn shown(probe: Probe, mode: ColorMode, variables: &[(&str, &str)]) -> bool {
    let lookup = |name: &str| {
        variables
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| (*value).to_owned())
    };
    Terminal::from_probe(probe, mode, DetectOptions::new(), &lookup).hyperlinks()
}

#[rstest]
#[case::iterm(&[("TERM_PROGRAM", "iTerm.app")])]
#[case::wezterm(&[("TERM_PROGRAM", "WezTerm")])]
#[case::vscode(&[("TERM_PROGRAM", "vscode")])]
#[case::ghostty_program(&[("TERM_PROGRAM", "ghostty")])]
#[case::rex_program(&[("TERM_PROGRAM", "rex")])]
#[case::kitty_term(&[("TERM", "xterm-kitty")])]
#[case::ghostty_term(&[("TERM", "xterm-ghostty")])]
#[case::rex_term(&[("TERM", "xterm-rex")])]
#[case::vte_5000(&[("VTE_VERSION", "5000")])]
#[case::vte_7603(&[("VTE_VERSION", "7603")])]
#[case::wt_session(&[("WT_SESSION", "0f5d9cb1-4e4a-4a0e-8b1c-3a0c1c8f5e11")])]
fn every_allow_listed_terminal_shows_links_on_a_terminal(#[case] variables: &[(&str, &str)]) {
    assert!(shown(TERMINAL, ColorMode::Auto, variables), "{variables:?}");
}

#[rstest]
#[case::empty(&[])]
#[case::apple_terminal(&[("TERM_PROGRAM", "Apple_Terminal")])]
#[case::tmux(&[("TERM_PROGRAM", "tmux")])]
#[case::iterm_lowercase(&[("TERM_PROGRAM", "iterm.app")])]
#[case::xterm_256color(&[("TERM", "xterm-256color")])]
#[case::screen(&[("TERM", "screen")])]
#[case::vte_4999(&[("VTE_VERSION", "4999")])]
#[case::vte_dotted(&[("VTE_VERSION", "0.50.0")])]
#[case::vte_empty(&[("VTE_VERSION", "")])]
#[case::wt_session_empty(&[("WT_SESSION", "")])]
fn a_terminal_off_the_list_shows_no_links(#[case] variables: &[(&str, &str)]) {
    assert!(
        !shown(TERMINAL, ColorMode::Auto, variables),
        "{variables:?}"
    );
}

#[rstest]
fn force_hyperlink_turns_links_on_for_a_terminal_off_the_list(
    #[values("1", "true", "yes", "2")] value: &str,
) {
    let variables = [("FORCE_HYPERLINK", value), ("TERM", "xterm-256color")];
    assert!(
        shown(TERMINAL, ColorMode::Auto, &variables),
        "FORCE_HYPERLINK={value}"
    );
}

#[rstest]
fn force_hyperlink_zero_or_false_turns_links_off_on_the_list(
    #[values("0", "false")] value: &str,
    #[values(
        ("TERM_PROGRAM", "iTerm.app"),
        ("TERM", "xterm-kitty"),
        ("VTE_VERSION", "7603"),
        ("WT_SESSION", "1")
    )]
    listed: (&str, &str),
) {
    let variables = [("FORCE_HYPERLINK", value), listed];
    assert!(
        !shown(TERMINAL, ColorMode::Auto, &variables),
        "FORCE_HYPERLINK={value} {listed:?}"
    );
}

#[test]
fn an_empty_force_hyperlink_leaves_the_decision_to_the_list() {
    assert!(!shown(
        TERMINAL,
        ColorMode::Auto,
        &[("FORCE_HYPERLINK", "")]
    ));
    assert!(shown(
        TERMINAL,
        ColorMode::Auto,
        &[("FORCE_HYPERLINK", ""), ("TERM_PROGRAM", "WezTerm")]
    ));
}

#[test]
fn a_stream_with_colour_off_never_shows_links() {
    let forced = [("FORCE_HYPERLINK", "1"), ("TERM_PROGRAM", "WezTerm")];
    assert!(!shown(PIPE, ColorMode::Auto, &forced));
    assert!(!shown(TERMINAL, ColorMode::Never, &forced));
    assert!(!shown(
        TERMINAL,
        ColorMode::Auto,
        &[("FORCE_HYPERLINK", "1"), ("NO_COLOR", "1")]
    ));
    assert!(!shown(
        TERMINAL,
        ColorMode::Auto,
        &[("FORCE_HYPERLINK", "1"), ("TERM", "dumb")]
    ));
    assert!(!shown(
        TERMINAL,
        ColorMode::Auto,
        &[("FORCE_HYPERLINK", "1"), ("CLICOLOR", "0")]
    ));
}

#[test]
fn a_redirected_stream_with_colour_on_follows_the_same_rules() {
    assert!(shown(PIPE, ColorMode::Always, &[("FORCE_HYPERLINK", "1")]));
    assert!(shown(
        PIPE,
        ColorMode::Auto,
        &[("FORCE_COLOR", "1"), ("TERM_PROGRAM", "ghostty")]
    ));
    assert!(!shown(PIPE, ColorMode::Always, &[]));
    assert!(!shown(
        PIPE,
        ColorMode::Always,
        &[("FORCE_HYPERLINK", "0"), ("TERM_PROGRAM", "ghostty")]
    ));
}

#[test]
fn a_depth_override_keeps_the_decision() {
    let on = terminal(TERMINAL, ColorMode::Auto, &[("FORCE_HYPERLINK", "1")]);
    assert!(on.at_depth(ColorDepth::Ansi256).hyperlinks());
}

#[test]
fn the_console_writes_links_where_the_stream_shows_them() {
    let text = Text::linked("notes", Style::new(), link());
    let shown = console(TERMINAL, ColorMode::Auto, &[("FORCE_HYPERLINK", "1")]);
    assert_eq!(shown.render(&text), format!("{OPEN}notes{CLOSE}\n"));

    let hidden = console(TERMINAL, ColorMode::Auto, &[]);
    assert_eq!(hidden.render(&text), "notes\n");
}

#[test]
fn a_pipe_with_colour_off_carries_no_osc_8_even_when_forced() {
    let text = Text::linked("notes", red(), link());
    let piped = console(PIPE, ColorMode::Auto, &[("FORCE_HYPERLINK", "1")]);
    assert_eq!(piped.render(&text), "notes\n");
}

#[test]
fn a_linked_span_is_opened_and_closed_around_its_text() {
    let lines = [Line::from_iter([
        Span::new("see ", Style::new()),
        Span::linked("notes", Style::new(), link()),
        Span::new(" now", Style::new()),
    ])];
    assert_eq!(
        encode(Hyperlinks::On, Some(ColorDepth::TrueColor), &lines),
        format!("see {OPEN}notes{CLOSE} now\n")
    );
}

#[test]
fn links_off_writes_the_text_and_no_link() {
    let lines = [Line::from(Span::linked("notes", red(), link()))];
    assert_eq!(
        encode(Hyperlinks::Off, Some(ColorDepth::Ansi16), &lines),
        "\u{1b}[31mnotes\u{1b}[0m\n"
    );
    assert_eq!(
        Encoder::new(Some(ColorDepth::Ansi16)).encode(&lines),
        "\u{1b}[31mnotes\u{1b}[0m\n"
    );
}

#[test]
fn an_encoder_with_no_depth_writes_no_link_either() {
    let lines = [Line::from(Span::linked("notes", red(), link()))];
    assert_eq!(encode(Hyperlinks::On, None, &lines), "notes\n");
}

#[test]
fn the_link_sits_inside_the_style() {
    let lines = [Line::from(Span::linked("notes", red(), link()))];
    assert_eq!(
        encode(Hyperlinks::On, Some(ColorDepth::Ansi16), &lines),
        format!("{ESC}[31m{OPEN}notes{CLOSE}{ESC}[0m\n")
    );
}

#[test]
fn a_link_stays_open_across_a_change_of_style() {
    let bold = Style::new().effects(Effects::BOLD);
    let lines = [Line::from_iter([
        Span::linked("ab", red(), link()),
        Span::linked("cd", bold, link()),
    ])];
    assert_eq!(
        encode(Hyperlinks::On, Some(ColorDepth::Ansi16), &lines),
        format!("{ESC}[31m{OPEN}ab{ESC}[0m{ESC}[1mcd{CLOSE}{ESC}[0m\n")
    );
}

#[test]
fn a_different_link_closes_the_open_one_first() {
    let other = Link::new("https://example.test/other").unwrap();
    let lines = [Line::from_iter([
        Span::linked("a", Style::new(), link()),
        Span::linked("b", Style::new(), other),
    ])];
    assert_eq!(
        encode(Hyperlinks::On, Some(ColorDepth::TrueColor), &lines),
        format!("{OPEN}a{CLOSE}{ESC}]8;;https://example.test/other{ESC}\\b{CLOSE}\n")
    );
}

#[test]
fn a_link_open_at_the_end_of_a_line_is_closed_there() {
    let lines = [
        Line::from(Span::linked("first", Style::new(), link())),
        Line::from(Span::linked("second", Style::new(), link())),
        Line::from(Span::new("third", fg(AnsiColor::Green))),
    ];
    assert_eq!(
        encode(Hyperlinks::On, Some(ColorDepth::Ansi16), &lines),
        // ast-grep-ignore: no-escaped-newline -- TODO(CTC-075)
        format!("{OPEN}first{CLOSE}\n{OPEN}second{CLOSE}\n{ESC}[32mthird{ESC}[0m\n")
    );
}

#[test]
fn an_empty_linked_span_writes_nothing() {
    let lines = [Line::from_iter([
        Span::linked("", Style::new(), link()),
        Span::new("text", Style::new()),
    ])];
    assert_eq!(
        encode(Hyperlinks::On, Some(ColorDepth::TrueColor), &lines),
        "text\n"
    );
}

#[test]
fn a_wrapped_linked_span_closes_its_link_on_every_line() {
    let text = Text::linked("alpha beta gamma delta", Style::new(), link());
    let lines = text.render(&Context::new(11));
    assert_eq!(lines.len(), 2);
    assert_eq!(
        encode(Hyperlinks::On, Some(ColorDepth::TrueColor), &lines),
        // ast-grep-ignore: no-escaped-newline -- TODO(CTC-075)
        format!("{OPEN}alpha beta{CLOSE}\n{OPEN}gamma delta{CLOSE}\n")
    );
}
