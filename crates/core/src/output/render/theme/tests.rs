use ctl_text::Style;
use ctl_text::anstyle::{AnsiColor, Color, Effects};

use super::Theme;
use crate::document::{NoticeLevel, Role};

#[test]
fn the_default_palette_is_bold_named_colours() {
    let theme = Theme::default();
    let cyan = Style::new()
        .bold()
        .fg_color(Some(Color::Ansi(AnsiColor::Cyan)));
    assert_eq!(theme.role_style(Role::Heading), cyan);
    assert_eq!(theme.role_style(Role::Plain), Style::new());
    assert_eq!(theme.role_style(Role::Id), Style::new().bold());
    assert_eq!(
        theme.label_style(NoticeLevel::Error),
        theme.role_style(Role::Error)
    );
}

#[test]
fn replacing_one_role_keeps_the_others() {
    let underline = Style::new().effects(Effects::UNDERLINE);
    let theme = Theme::new().style(Role::Muted, underline);
    assert_eq!(theme.role_style(Role::Muted), underline);
    assert_eq!(
        theme.role_style(Role::Metavar),
        Theme::new().role_style(Role::Metavar)
    );
    assert_eq!(
        theme.label_style(NoticeLevel::Warning),
        Theme::new().label_style(NoticeLevel::Warning)
    );
}

#[test]
fn a_notice_label_has_its_own_style() {
    let plain = Theme::new().notice_style(NoticeLevel::Success, Style::new());
    assert_eq!(plain.label_style(NoticeLevel::Success), Style::new());
    assert_eq!(
        plain.role_style(Role::Success),
        Theme::new().role_style(Role::Success)
    );
}

#[test]
fn a_notice_label_follows_its_role_until_given_its_own_style() {
    let magenta = Style::new().fg_color(Some(Color::Ansi(AnsiColor::Magenta)));
    let follows = Theme::new().style(Role::Error, magenta);
    assert_eq!(follows.label_style(NoticeLevel::Error), magenta);

    let underline = Style::new().effects(Effects::UNDERLINE);
    let own = Theme::new()
        .notice_style(NoticeLevel::Error, underline)
        .style(Role::Error, magenta);
    assert_eq!(own.label_style(NoticeLevel::Error), underline);
    assert_eq!(own.role_style(Role::Error), magenta);
}
