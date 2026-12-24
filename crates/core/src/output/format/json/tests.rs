use ctl_term::Stream;

use super::JSON;
use crate::color::ColorMode;
use crate::format::{Format, Sink};
use crate::model::{Envelope, ErrorBody};
use crate::render::RenderOptions;
use crate::view::JsonLayout;

fn error_text(layout: JsonLayout) -> String {
    let mut written = Vec::new();
    let mut sink = Sink::new(
        &mut written,
        Stream::Stderr,
        &RenderOptions::new(ColorMode::Never),
        layout,
        &JSON,
    );
    JSON.write_error(&ErrorBody::new("toy", "failed"), &mut sink)
        .unwrap();
    String::from_utf8(written).unwrap()
}

#[test]
fn an_error_is_the_text_of_its_envelope() {
    let error = ErrorBody::new("toy", "failed")
        .code("usage")
        .causes(["why"]);
    let mut written = Vec::new();
    let mut sink = Sink::new(
        &mut written,
        Stream::Stderr,
        &RenderOptions::new(ColorMode::Never),
        JsonLayout::Compact,
        &JSON,
    );
    JSON.write_error(&error, &mut sink).unwrap();
    let envelope = serde_json::to_string(&Envelope::<()>::err(error)).unwrap();
    assert_eq!(String::from_utf8(written).unwrap(), format!("{envelope}\n"));
}

#[test]
fn error_envelopes_follow_the_json_layout() {
    let pretty = error_text(JsonLayout::Pretty);
    assert!(
        pretty.lines().skip(1).any(|line| line.starts_with("  ")),
        "{pretty}"
    );
    let compact = error_text(JsonLayout::Compact);
    assert_eq!(compact.lines().count(), 1, "{compact}");
}
