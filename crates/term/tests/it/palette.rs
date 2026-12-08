//! The nearest-colour conversions, as pure functions.

use ctl_term::{ColorDepth, ansi256_to_ansi16, rgb_to_ansi16, rgb_to_ansi256};
use ctl_text::anstyle::{Ansi256Color, AnsiColor, Color, RgbColor};
use rstest::rstest;

#[rstest]
#[case::black((0, 0, 0), 16)]
#[case::white((255, 255, 255), 231)]
#[case::red((255, 0, 0), 196)]
#[case::green((0, 255, 0), 46)]
#[case::blue((0, 0, 255), 21)]
#[case::steel((95, 135, 175), 67)]
#[case::mid_gray((128, 128, 128), 244)]
#[case::near_black((8, 8, 8), 232)]
#[case::near_white((238, 238, 238), 255)]
#[case::bright_gray((250, 250, 250), 231)]
#[case::dark_gray((4, 4, 4), 16)]
fn rgb_maps_to_the_nearest_palette_colour(
    #[case] (red, green, blue): (u8, u8, u8),
    #[case] expected: u8,
) {
    let nearest = rgb_to_ansi256(RgbColor(red, green, blue));
    assert_eq!(nearest, Ansi256Color(expected), "({red}, {green}, {blue})");
}

#[test]
fn rgb_never_maps_to_the_redefinable_colours() {
    for red in (0..=255).step_by(15) {
        for green in (0..=255).step_by(15) {
            for blue in (0..=255).step_by(15) {
                let nearest = rgb_to_ansi256(RgbColor(red, green, blue));
                assert!(nearest.index() >= 16, "({red}, {green}, {blue})");
            }
        }
    }
}

#[rstest]
#[case::black((0, 0, 0), AnsiColor::Black)]
#[case::bright_red((255, 0, 0), AnsiColor::BrightRed)]
#[case::red((205, 0, 0), AnsiColor::Red)]
#[case::bright_green((0, 255, 0), AnsiColor::BrightGreen)]
#[case::blue((0, 0, 238), AnsiColor::Blue)]
#[case::bright_yellow((255, 255, 0), AnsiColor::BrightYellow)]
#[case::bright_white((255, 255, 255), AnsiColor::BrightWhite)]
#[case::bright_black((127, 127, 127), AnsiColor::BrightBlack)]
#[case::white((220, 220, 220), AnsiColor::White)]
fn rgb_maps_to_the_nearest_named_colour(
    #[case] (red, green, blue): (u8, u8, u8),
    #[case] expected: AnsiColor,
) {
    assert_eq!(
        rgb_to_ansi16(RgbColor(red, green, blue)),
        expected,
        "({red}, {green}, {blue})"
    );
}

#[rstest]
#[case::black(16, AnsiColor::Black)]
#[case::bright_red(196, AnsiColor::BrightRed)]
#[case::blue(21, AnsiColor::Blue)]
#[case::bright_white(231, AnsiColor::BrightWhite)]
#[case::bright_black(244, AnsiColor::BrightBlack)]
#[case::white(255, AnsiColor::White)]
fn a_palette_colour_maps_to_the_nearest_named_colour(
    #[case] index: u8,
    #[case] expected: AnsiColor,
) {
    assert_eq!(ansi256_to_ansi16(Ansi256Color(index)), expected, "{index}");
}

#[test]
fn the_first_sixteen_palette_colours_are_the_named_colours() {
    for index in 0..16 {
        let palette = Ansi256Color(index);
        let named = palette.into_ansi();
        assert_eq!(Some(ansi256_to_ansi16(palette)), named, "{index}");
    }
}

#[rstest]
#[case::named_at_ansi16(ColorDepth::Ansi16, Color::Ansi(AnsiColor::Cyan))]
#[case::named_at_ansi256(ColorDepth::Ansi256, Color::Ansi(AnsiColor::Cyan))]
#[case::named_at_truecolor(ColorDepth::TrueColor, Color::Ansi(AnsiColor::Cyan))]
#[case::palette_at_ansi256(ColorDepth::Ansi256, Color::Ansi256(Ansi256Color(100)))]
#[case::palette_at_truecolor(ColorDepth::TrueColor, Color::Ansi256(Ansi256Color(100)))]
#[case::rgb_at_truecolor(ColorDepth::TrueColor, Color::Rgb(RgbColor(1, 2, 3)))]
fn a_colour_that_fits_the_depth_is_unchanged(#[case] depth: ColorDepth, #[case] color: Color) {
    assert_eq!(depth.downgrade(color), color);
}

#[test]
fn a_colour_is_converted_to_the_nearest_the_depth_can_show() {
    let rgb = Color::Rgb(RgbColor(255, 0, 0));
    assert_eq!(
        ColorDepth::Ansi256.downgrade(rgb),
        Color::Ansi256(Ansi256Color(196))
    );
    assert_eq!(
        ColorDepth::Ansi16.downgrade(rgb),
        Color::Ansi(AnsiColor::BrightRed)
    );
    assert_eq!(
        ColorDepth::Ansi16.downgrade(Color::Ansi256(Ansi256Color(196))),
        Color::Ansi(AnsiColor::BrightRed)
    );
}
