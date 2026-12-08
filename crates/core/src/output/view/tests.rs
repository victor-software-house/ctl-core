use super::View;
use crate::color::ColorMode;
use crate::format::{FormatName, JSON, PRETTY};
use crate::view::JsonLayout;

#[test]
fn the_environment_picks_the_json_layout_the_owner_left_open() {
    let compact = |name: &str| (name == "CTL_CORE_JSON_LAYOUT").then(|| "compact".to_owned());
    let view = View::new(&JSON, ColorMode::Never);
    assert_eq!(view.json_layout_with(compact), JsonLayout::Compact);
    assert_eq!(
        view.json_layout(JsonLayout::Pretty)
            .json_layout_with(compact),
        JsonLayout::Pretty
    );
    assert_eq!(
        view.json_layout_envs(&[]).json_layout_with(compact),
        JsonLayout::Pretty
    );
}

#[cfg(feature = "app")]
#[test]
fn view_warnings_cover_styles_and_the_json_layout() {
    let typos = |name: &str| match name {
        "CTL_CORE_LIST_STYLE" => Some("boxes".to_owned()),
        "CTL_CORE_JSON_LAYOUT" => Some("tight".to_owned()),
        _ => None,
    };
    let view = View::new(&PRETTY, ColorMode::Never);
    assert_eq!(
        view.env_warnings(typos),
        [
            "CTL_CORE_LIST_STYLE=boxes is ignored; use one of grid, header-rule, plain",
            "CTL_CORE_JSON_LAYOUT=tight is ignored; use one of pretty, compact, pretty-on-terminal",
        ]
    );
}

#[test]
fn views_compare_by_format_name_and_by_how_it_was_chosen() {
    let json = View::new(&JSON, ColorMode::Never);
    assert_eq!(json, View::new(&JSON, ColorMode::Never));
    assert_ne!(json, View::new(&PRETTY, ColorMode::Never));
    assert_ne!(
        json,
        View::requested(Some(FormatName::JSON), ColorMode::Never)
    );
    assert_eq!(json.format(), FormatName::JSON);
    assert!(json.is_machine());
    assert!(!View::new(&PRETTY, ColorMode::Never).is_machine());
}
