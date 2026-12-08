//! `Terminal::from_probe` over every variable that decides colour, depth, and
//! width: each alone and in conflicting pairs.

use ctl_term::{ColorDepth, ColorMode, DetectOptions, Probe, Terminal};
use rstest::rstest;

use crate::common::{PIPE, TERMINAL, Variables, lookup, terminal};

/// Which streams show colour under `ColorMode::Auto` for one environment.
#[derive(Clone, Copy)]
enum AutoColor {
    Off,
    TerminalOnly,
    Both,
}

impl AutoColor {
    const fn on_pipe(self) -> bool {
        matches!(self, Self::Both)
    }

    const fn on_terminal(self) -> bool {
        matches!(self, Self::TerminalOnly | Self::Both)
    }
}

#[rstest]
#[case::no_variable(&[], AutoColor::TerminalOnly)]
#[case::no_color_set(&[("NO_COLOR", "1")], AutoColor::Off)]
#[case::no_color_empty(&[("NO_COLOR", "")], AutoColor::TerminalOnly)]
#[case::clicolor_force_1(&[("CLICOLOR_FORCE", "1")], AutoColor::Both)]
#[case::clicolor_force_0(&[("CLICOLOR_FORCE", "0")], AutoColor::TerminalOnly)]
#[case::clicolor_force_empty(&[("CLICOLOR_FORCE", "")], AutoColor::TerminalOnly)]
#[case::force_color_1(&[("FORCE_COLOR", "1")], AutoColor::Both)]
#[case::force_color_3(&[("FORCE_COLOR", "3")], AutoColor::Both)]
#[case::force_color_true(&[("FORCE_COLOR", "true")], AutoColor::Both)]
#[case::force_color_0(&[("FORCE_COLOR", "0")], AutoColor::TerminalOnly)]
#[case::force_color_false(&[("FORCE_COLOR", "false")], AutoColor::TerminalOnly)]
#[case::force_color_empty(&[("FORCE_COLOR", "")], AutoColor::TerminalOnly)]
#[case::clicolor_0(&[("CLICOLOR", "0")], AutoColor::Off)]
#[case::clicolor_1(&[("CLICOLOR", "1")], AutoColor::TerminalOnly)]
#[case::term_dumb(&[("TERM", "dumb")], AutoColor::Off)]
#[case::term_xterm(&[("TERM", "xterm")], AutoColor::TerminalOnly)]
#[case::no_color_over_clicolor_force(&[("NO_COLOR", "1"), ("CLICOLOR_FORCE", "1")], AutoColor::Off)]
#[case::no_color_over_force_color(&[("NO_COLOR", "1"), ("FORCE_COLOR", "1")], AutoColor::Off)]
#[case::no_color_over_both_forces(
    &[("NO_COLOR", "1"), ("CLICOLOR_FORCE", "1"), ("FORCE_COLOR", "3")],
    AutoColor::Off
)]
#[case::no_color_over_clicolor_1(&[("NO_COLOR", "1"), ("CLICOLOR", "1")], AutoColor::Off)]
#[case::empty_no_color_does_not_beat_clicolor_force(
    &[("NO_COLOR", ""), ("CLICOLOR_FORCE", "1")],
    AutoColor::Both
)]
#[case::clicolor_force_1_with_force_color_0(
    &[("CLICOLOR_FORCE", "1"), ("FORCE_COLOR", "0")],
    AutoColor::Both
)]
#[case::clicolor_force_0_with_force_color_1(
    &[("CLICOLOR_FORCE", "0"), ("FORCE_COLOR", "1")],
    AutoColor::Both
)]
#[case::clicolor_force_0_with_force_color_0(
    &[("CLICOLOR_FORCE", "0"), ("FORCE_COLOR", "0")],
    AutoColor::TerminalOnly
)]
#[case::clicolor_force_over_clicolor_0(
    &[("CLICOLOR_FORCE", "1"), ("CLICOLOR", "0")],
    AutoColor::Both
)]
#[case::clicolor_force_over_term_dumb(
    &[("CLICOLOR_FORCE", "1"), ("TERM", "dumb")],
    AutoColor::Both
)]
#[case::force_color_over_clicolor_0(
    &[("FORCE_COLOR", "1"), ("CLICOLOR", "0")],
    AutoColor::Both
)]
#[case::force_color_over_term_dumb(
    &[("FORCE_COLOR", "1"), ("TERM", "dumb")],
    AutoColor::Both
)]
#[case::force_color_0_with_clicolor_0(
    &[("FORCE_COLOR", "0"), ("CLICOLOR", "0")],
    AutoColor::Off
)]
#[case::force_color_0_with_term_dumb(
    &[("FORCE_COLOR", "0"), ("TERM", "dumb")],
    AutoColor::Off
)]
#[case::clicolor_0_with_term_dumb(&[("CLICOLOR", "0"), ("TERM", "dumb")], AutoColor::Off)]
#[case::clicolor_1_does_not_beat_term_dumb(&[("CLICOLOR", "1"), ("TERM", "dumb")], AutoColor::Off)]
fn auto_colour_follows_the_fixed_order(#[case] variables: Variables, #[case] expected: AutoColor) {
    let pipe = terminal(PIPE, ColorMode::Auto, variables);
    assert_eq!(pipe.color().is_some(), expected.on_pipe());
    assert!(!pipe.is_attached());
    let tty = terminal(TERMINAL, ColorMode::Auto, variables);
    assert_eq!(tty.color().is_some(), expected.on_terminal());
    assert!(tty.is_attached());
}

#[rstest]
#[case::no_variable(&[])]
#[case::no_color_set(&[("NO_COLOR", "1")])]
#[case::no_color_empty(&[("NO_COLOR", "")])]
#[case::clicolor_force_1(&[("CLICOLOR_FORCE", "1")])]
#[case::clicolor_force_0(&[("CLICOLOR_FORCE", "0")])]
#[case::clicolor_force_empty(&[("CLICOLOR_FORCE", "")])]
#[case::force_color_1(&[("FORCE_COLOR", "1")])]
#[case::force_color_3(&[("FORCE_COLOR", "3")])]
#[case::force_color_true(&[("FORCE_COLOR", "true")])]
#[case::force_color_0(&[("FORCE_COLOR", "0")])]
#[case::force_color_false(&[("FORCE_COLOR", "false")])]
#[case::force_color_empty(&[("FORCE_COLOR", "")])]
#[case::clicolor_0(&[("CLICOLOR", "0")])]
#[case::clicolor_1(&[("CLICOLOR", "1")])]
#[case::term_dumb(&[("TERM", "dumb")])]
#[case::term_xterm(&[("TERM", "xterm")])]
#[case::no_color_over_clicolor_force(&[("NO_COLOR", "1"), ("CLICOLOR_FORCE", "1")])]
#[case::no_color_over_force_color(&[("NO_COLOR", "1"), ("FORCE_COLOR", "1")])]
#[case::no_color_over_both_forces(
    &[("NO_COLOR", "1"), ("CLICOLOR_FORCE", "1"), ("FORCE_COLOR", "3")]
)]
#[case::no_color_over_clicolor_1(&[("NO_COLOR", "1"), ("CLICOLOR", "1")])]
#[case::empty_no_color_does_not_beat_clicolor_force(&[("NO_COLOR", ""), ("CLICOLOR_FORCE", "1")])]
#[case::clicolor_force_1_with_force_color_0(&[("CLICOLOR_FORCE", "1"), ("FORCE_COLOR", "0")])]
#[case::clicolor_force_0_with_force_color_1(&[("CLICOLOR_FORCE", "0"), ("FORCE_COLOR", "1")])]
#[case::clicolor_force_0_with_force_color_0(&[("CLICOLOR_FORCE", "0"), ("FORCE_COLOR", "0")])]
#[case::clicolor_force_over_clicolor_0(&[("CLICOLOR_FORCE", "1"), ("CLICOLOR", "0")])]
#[case::clicolor_force_over_term_dumb(&[("CLICOLOR_FORCE", "1"), ("TERM", "dumb")])]
#[case::force_color_over_clicolor_0(&[("FORCE_COLOR", "1"), ("CLICOLOR", "0")])]
#[case::force_color_over_term_dumb(&[("FORCE_COLOR", "1"), ("TERM", "dumb")])]
#[case::force_color_0_with_clicolor_0(&[("FORCE_COLOR", "0"), ("CLICOLOR", "0")])]
#[case::force_color_0_with_term_dumb(&[("FORCE_COLOR", "0"), ("TERM", "dumb")])]
#[case::clicolor_0_with_term_dumb(&[("CLICOLOR", "0"), ("TERM", "dumb")])]
#[case::clicolor_1_does_not_beat_term_dumb(&[("CLICOLOR", "1"), ("TERM", "dumb")])]
fn an_explicit_mode_ignores_the_colour_variables(
    #[case] variables: Variables,
    #[values(PIPE, TERMINAL)] probe: Probe,
) {
    let always = terminal(probe, ColorMode::Always, variables);
    assert!(always.color().is_some());
    let never = terminal(probe, ColorMode::Never, variables);
    assert_eq!(never.color(), None);
}

#[test]
fn the_default_mode_is_auto() {
    assert_eq!(ColorMode::default(), ColorMode::Auto);
}

#[rstest]
#[case::no_variable(&[], ColorDepth::Ansi16)]
#[case::colorterm_truecolor(&[("COLORTERM", "truecolor")], ColorDepth::TrueColor)]
#[case::colorterm_24bit(&[("COLORTERM", "24bit")], ColorDepth::TrueColor)]
#[case::colorterm_yes(&[("COLORTERM", "yes")], ColorDepth::Ansi16)]
#[case::colorterm_empty(&[("COLORTERM", "")], ColorDepth::Ansi16)]
#[case::term_xterm_256color(&[("TERM", "xterm-256color")], ColorDepth::Ansi256)]
#[case::term_screen_256color(&[("TERM", "screen-256color")], ColorDepth::Ansi256)]
#[case::term_xterm(&[("TERM", "xterm")], ColorDepth::Ansi16)]
#[case::term_dumb(&[("TERM", "dumb")], ColorDepth::Ansi16)]
#[case::force_color_3(&[("FORCE_COLOR", "3")], ColorDepth::TrueColor)]
#[case::force_color_2(&[("FORCE_COLOR", "2")], ColorDepth::Ansi256)]
#[case::force_color_1(&[("FORCE_COLOR", "1")], ColorDepth::Ansi16)]
#[case::force_color_0(&[("FORCE_COLOR", "0")], ColorDepth::Ansi16)]
#[case::colorterm_beats_term(
    &[("COLORTERM", "truecolor"), ("TERM", "xterm-256color")],
    ColorDepth::TrueColor
)]
#[case::force_color_3_beats_term(
    &[("FORCE_COLOR", "3"), ("TERM", "xterm-256color")],
    ColorDepth::TrueColor
)]
#[case::colorterm_beats_force_color_2(
    &[("COLORTERM", "truecolor"), ("FORCE_COLOR", "2")],
    ColorDepth::TrueColor
)]
#[case::force_color_2_beats_term_xterm(
    &[("FORCE_COLOR", "2"), ("TERM", "xterm")],
    ColorDepth::Ansi256
)]
#[case::force_color_1_keeps_term_256color(
    &[("FORCE_COLOR", "1"), ("TERM", "xterm-256color")],
    ColorDepth::Ansi256
)]
fn depth_follows_colorterm_term_and_force_color(
    #[case] variables: Variables,
    #[case] depth: ColorDepth,
    #[values(PIPE, TERMINAL)] probe: Probe,
) {
    let always = terminal(probe, ColorMode::Always, variables);
    assert_eq!(always.color(), Some(depth));
}

#[test]
fn a_forced_colour_takes_the_depth_the_variables_give() {
    let variables: Variables = &[("FORCE_COLOR", "3")];
    let terminal = terminal(PIPE, ColorMode::Auto, variables);
    assert_eq!(terminal.color(), Some(ColorDepth::TrueColor));
}

#[rstest]
fn at_depth_replaces_the_depth_of_a_coloured_terminal(
    #[values(ColorDepth::Ansi16, ColorDepth::Ansi256, ColorDepth::TrueColor)] depth: ColorDepth,
) {
    let coloured = terminal(PIPE, ColorMode::Always, &[("COLORTERM", "truecolor")]);
    assert_eq!(coloured.at_depth(depth).color(), Some(depth));
}

#[test]
fn at_depth_does_not_turn_colour_on() {
    let plain = terminal(PIPE, ColorMode::Never, &[]);
    assert_eq!(plain.at_depth(ColorDepth::TrueColor).color(), None);
}

#[test]
fn depths_are_ordered_from_fewest_colours_to_most() {
    assert!(ColorDepth::Ansi16 < ColorDepth::Ansi256);
    assert!(ColorDepth::Ansi256 < ColorDepth::TrueColor);
}

const fn window(columns: u16) -> Probe {
    Probe::terminal(Some(columns))
}

const UNSIZED_WINDOW: Probe = Probe::terminal(None);

/// The buffer variable ctl-core names, which `DetectOptions::new` does not
/// read.
const BUFFER_ENVS: &[&str] = &["CTL_CORE_COLUMN_BUFFER"];

const COLUMNS_100: Variables = &[("COLUMNS", "100")];

#[rstest]
#[case::pipe_default(PIPE, &[], DetectOptions::new(), Some(80))]
#[case::columns_on_pipe(PIPE, COLUMNS_100, DetectOptions::new(), Some(98))]
#[case::columns_zero(PIPE, &[("COLUMNS", "0")], DetectOptions::new(), Some(80))]
#[case::columns_not_a_number(PIPE, &[("COLUMNS", "wide")], DetectOptions::new(), Some(80))]
#[case::columns_negative(PIPE, &[("COLUMNS", "-5")], DetectOptions::new(), Some(80))]
#[case::columns_empty(PIPE, &[("COLUMNS", "")], DetectOptions::new(), Some(80))]
#[case::columns_above_u16(PIPE, &[("COLUMNS", "70000")], DetectOptions::new(), Some(80))]
#[case::columns_under_minimum(PIPE, &[("COLUMNS", "21")], DetectOptions::new(), Some(20))]
#[case::columns_narrower_than_minimum(PIPE, &[("COLUMNS", "15")], DetectOptions::new(), Some(15))]
#[case::window_beats_columns(window(120), &[("COLUMNS", "60")], DetectOptions::new(), Some(118))]
#[case::unsized_window_uses_columns(UNSIZED_WINDOW, &[("COLUMNS", "60")], DetectOptions::new(), Some(58))]
#[case::unsized_window_without_columns(UNSIZED_WINDOW, &[], DetectOptions::new(), Some(80))]
#[case::explicit_width_is_exact(window(120), COLUMNS_100, DetectOptions::new().width(50), Some(50))]
#[case::explicit_width_on_pipe(PIPE, &[], DetectOptions::new().width(50), Some(50))]
#[case::explicit_width_under_minimum(window(120), &[], DetectOptions::new().width(5), Some(5))]
#[case::explicit_width_zero_is_one(window(120), &[], DetectOptions::new().width(0), Some(1))]
#[case::window_zero_not_reported(window(0), &[("COLUMNS", "60")], DetectOptions::new(), Some(58))]
#[case::no_buffer(PIPE, COLUMNS_100, DetectOptions::new().column_buffer(0), Some(100))]
#[case::buffer_of_five(PIPE, COLUMNS_100, DetectOptions::new().column_buffer(5), Some(95))]
#[case::buffer_variable(
    PIPE,
    &[("COLUMNS", "100"), ("CTL_CORE_COLUMN_BUFFER", "4")],
    DetectOptions::new().column_buffer_envs(BUFFER_ENVS),
    Some(96)
)]
#[case::explicit_buffer_beats_variable(
    PIPE,
    &[("COLUMNS", "100"), ("CTL_CORE_COLUMN_BUFFER", "4")],
    DetectOptions::new().column_buffer_envs(BUFFER_ENVS).column_buffer(1),
    Some(99)
)]
#[case::buffer_variable_not_a_number(
    PIPE,
    &[("COLUMNS", "100"), ("CTL_CORE_COLUMN_BUFFER", "many")],
    DetectOptions::new().column_buffer_envs(BUFFER_ENVS),
    Some(98)
)]
#[case::replaced_buffer_names_first_number_wins(
    PIPE,
    &[("COLUMNS", "100"), ("FIRST", "x"), ("SECOND", "3"), ("THIRD", "9")],
    DetectOptions::new().column_buffer_envs(&["FIRST", "SECOND", "THIRD"]),
    Some(97)
)]
#[case::buffer_names_ignore_unlisted_var(
    PIPE,
    &[("COLUMNS", "100"), ("CTL_CORE_COLUMN_BUFFER", "4")],
    DetectOptions::new().column_buffer_envs(&["OTHER"]),
    Some(98)
)]
#[case::defaults_read_no_buffer_var(
    PIPE,
    &[("COLUMNS", "100"), ("CTL_CORE_COLUMN_BUFFER", "4")],
    DetectOptions::new(),
    Some(98)
)]
#[case::empty_buffer_names_read_no_var(
    PIPE,
    &[("COLUMNS", "100"), ("CTL_CORE_COLUMN_BUFFER", "4")],
    DetectOptions::new().column_buffer_envs(BUFFER_ENVS).column_buffer_envs(&[]),
    Some(98)
)]
#[case::no_minimum(PIPE, &[("COLUMNS", "3")], DetectOptions::new().minimum_width(0), Some(1))]
#[case::higher_minimum(PIPE, COLUMNS_100, DetectOptions::new().minimum_width(99), Some(99))]
#[case::minimum_below_buffered(PIPE, COLUMNS_100, DetectOptions::new().minimum_width(30), Some(98))]
#[case::custom_fallback(PIPE, &[], DetectOptions::new().fallback_width(Some(60)), Some(60))]
#[case::fallback_zero_is_one(PIPE, &[], DetectOptions::new().fallback_width(Some(0)), Some(1))]
#[case::no_fallback(PIPE, &[], DetectOptions::new().fallback_width(None), None)]
#[case::no_fallback_with_columns(PIPE, COLUMNS_100, DetectOptions::new().fallback_width(None), Some(98))]
#[case::fallback_not_buffered(
    PIPE,
    &[],
    DetectOptions::new().fallback_width(Some(10)).column_buffer(5),
    Some(10)
)]
fn width_follows_the_stream_then_columns_then_the_fallback(
    #[case] probe: Probe,
    #[case] variables: Variables,
    #[case] options: DetectOptions,
    #[case] expected: Option<u16>,
    #[values(ColorMode::Auto, ColorMode::Always, ColorMode::Never)] mode: ColorMode,
) {
    let terminal = Terminal::from_probe(probe, mode, options, &lookup(variables));
    assert_eq!(terminal.width(), expected, "under {mode:?}");
}
