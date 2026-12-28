//! Parameterized `rstest` + `insta` tests for opt-in bounded source excerpt
//! retention, byte spans, and `Input::without_source_context()` disable path.

use std::fmt::Write as _;

use ctl_input::{Format, Input, JSON, TOML, YAML};
use indoc::{formatdoc, indoc};
use insta::assert_snapshot;
use rstest::rstest;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[expect(dead_code, reason = "deserialized to exercise parse error spans")]
struct ServerConfig {
    host: String,
    port: u16,
}

#[rstest]
#[case::toml(
    "config.toml",
    &TOML,
    indoc! {r#"
        host = "127.0.0.1"
        port = "eighty"
    "#},
)]
#[case::yaml(
    "config.yaml",
    &YAML,
    indoc! {"
        host: 127.0.0.1
        port: eighty
    "},
)]
#[case::json(
    "config.json",
    &JSON,
    indoc! {r#"
        {
          "host": "127.0.0.1",
          "port": "eighty"
        }
    "#},
)]
fn opt_in_source_context_retains_bounded_excerpt_and_byte_span(
    #[case] name: &str,
    #[case] format: &'static dyn Format,
    #[case] text: &str,
) {
    let err = Input::new_with_format(name, text, format)
        .with_source_context()
        .parse::<ServerConfig>()
        .unwrap_err();
    let excerpt = err
        .source_excerpt()
        .expect("opt-in source context retains an excerpt");
    let problem = &err.problems[0];
    let raw_span = problem.span.clone().expect("problem carries byte span");
    let rebased = excerpt
        .rebase_span(raw_span)
        .expect("span rebases inside excerpt");
    let highlighted = &excerpt.text()[rebased.clone()];

    let line_start = excerpt.line_start();
    let byte_offset = excerpt.byte_offset();
    let excerpt_text = excerpt.text();
    let summary = formatdoc! {"
        display: {err}
        line_start: {line_start}
        byte_offset: {byte_offset}
        rebased: {rebased:?}
        highlighted: {highlighted:?}
        excerpt:
        {excerpt_text}
    "};
    let slug = name.replace('.', "_");
    assert_snapshot!(format!("source_context_{slug}"), summary);
}

#[test]
fn without_source_context_retains_zero_source_buffer() {
    let text = indoc! {r#"
        host = "127.0.0.1"
        port = "eighty"
    "#};
    let disabled = Input::new_with_format("config.toml", text, &TOML)
        .with_source_context()
        .without_source_context()
        .parse::<ServerConfig>()
        .unwrap_err();
    assert_eq!(disabled.source_excerpt(), None);
    assert!(disabled.problems[0].span.is_some());

    let default_off = Input::new_with_format("config.toml", text, &TOML)
        .parse::<ServerConfig>()
        .unwrap_err();
    assert_eq!(default_off.source_excerpt(), None);

    let zero_cap = Input::new_with_format("config.toml", text, &TOML)
        .source_context_bytes(0)
        .parse::<ServerConfig>()
        .unwrap_err();
    assert_eq!(zero_cap.source_excerpt(), None);
}

#[test]
fn oversized_input_slices_excerpt_strictly_within_byte_budget() {
    let mut lines = String::new();
    for idx in 1..=60 {
        let _ = writeln!(lines, "# comment line {idx:02} padding text");
    }
    lines.push_str(indoc! {r#"
        host = "127.0.0.1"
        port = "not-a-port"
    "#});
    for idx in 63..=120 {
        let _ = writeln!(lines, "# trailing comment line {idx:03}");
    }

    let err = Input::new_with_format("large.toml", &lines, &TOML)
        .source_context_bytes(256)
        .parse::<ServerConfig>()
        .unwrap_err();
    let excerpt = err.source_excerpt().expect("bounded excerpt retained");
    assert!(
        excerpt.text().len() <= 256,
        "excerpt length {} exceeded 256-byte cap",
        excerpt.text().len()
    );
    assert!(excerpt.line_start() > 50, "excerpt window jumps near error");
    let span = err.problems[0].span.clone().expect("byte span recorded");
    let rebased = excerpt
        .rebase_span(span)
        .expect("rebased span falls within bounded excerpt");
    assert_eq!(&excerpt.text()[rebased], r#""not-a-port""#);
}
