//! Parameterized `rstest` + `insta` tests for opt-in bounded source excerpt
//! retention, byte spans, and `Input::without_source_context()` disable path.

use std::{fmt::Write as _, slice};

use ctl_input::{
    Format, Input, InputError, JSON, LeadingContext, Problem, SourceExcerpt, TOML, YAML,
};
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

#[test]
fn oversized_single_line_uses_earliest_span_and_handles_edge_cases() {
    let prefix = "a".repeat(200);
    let middle = "b".repeat(200);
    let source = formatdoc! {"
        {prefix}EARLY{middle}
        LATE
    "};
    let early_start = 200;
    let late_start = source.find("LATE").unwrap();

    // Reverse span order: later line first, earliest line second.
    let excerpt = SourceExcerpt::extract(
        &source,
        0,
        &[late_start..(late_start + 4), early_start..(early_start + 5)],
        64,
    )
    .expect("non-empty bounded window around earliest span");
    assert!(
        excerpt.text().len() <= 64,
        "excerpt length {} exceeded 64-byte cap",
        excerpt.text().len()
    );
    assert!(
        excerpt.text().contains("EARLY"),
        "window must cover earliest span, got: {:?}",
        excerpt.text()
    );
    assert_eq!(excerpt.line_start(), 1);
    assert!(excerpt.starts_mid_line());
    assert_eq!(excerpt.rebase_span(0..1), None);
    assert_eq!(SourceExcerpt::extract("", 0, &[], 64), None);
    assert_eq!(SourceExcerpt::extract("abc", 0, &[], 0), None);

    // Focus near the end of an oversized line shifts left to use the full
    // budget.
    let tail_line = format!("{}TAIL", "x".repeat(200));
    let tail_focus = tail_line.len() - 4;
    let tail_span = tail_focus..tail_line.len();
    let tail_excerpt = SourceExcerpt::extract(&tail_line, 0, slice::from_ref(&tail_span), 64)
        .expect("tail excerpt uses full budget");
    assert_eq!(tail_excerpt.text().len(), 64);
    assert!(tail_excerpt.starts_mid_line());
    assert!(tail_excerpt.text().ends_with("TAIL"));

    let fallback = SourceExcerpt::extract(
        indoc! {"
            line1
            line2
        "},
        2,
        &[],
        64,
    )
    .expect("empty spans fall back to first line");
    assert_eq!(fallback.line_start(), 3);
    assert_eq!(fallback.byte_offset(), 0);
    assert!(!fallback.starts_mid_line());
    assert_eq!(fallback.leading_context(), &LeadingContext::Clean);

    let attached = InputError::whole("demo.toml", "bad file").with_source_excerpt(fallback.clone());
    assert_eq!(attached.source_excerpt(), Some(&fallback));
    assert_eq!(Problem::new("oops").line(2).column(3).line, Some(2));
}

#[test]
fn leading_context_detects_yaml_block_toml_multiline_and_clean_arrays() {
    // Truncated YAML block scalar retains exact enclosing key and indent.
    let yaml_doc = indoc! {r#"
        private_key: |
          line_one_padding_text
          line_two_padding_text
          line_three_padding_text
          MIIEvQIBADANBg==
        port: "bad"
    "#};
    let bad_pos = yaml_doc.find("bad").unwrap();
    let bad_span = bad_pos..(bad_pos + 3);
    let yaml_excerpt = SourceExcerpt::extract(yaml_doc, 0, slice::from_ref(&bad_span), 48)
        .expect("bounded yaml excerpt");
    assert!(yaml_excerpt.byte_offset() > 0);
    assert_eq!(
        yaml_excerpt.leading_context(),
        &LeadingContext::YamlBlock {
            key: "private_key".to_owned(),
            key_indent: 0,
        }
    );

    // Truncated TOML triple-quoted string retains exact key and delimiter.
    let toml_doc = indoc! {r#"
        token = """
        line_one_padding_text
        line_two_padding_text
        abc=def
        """
        port = "bad"
    "#};
    let toml_bad = toml_doc.find("bad").unwrap();
    let toml_span = toml_bad..(toml_bad + 3);
    let toml_excerpt = SourceExcerpt::extract(toml_doc, 0, slice::from_ref(&toml_span), 40)
        .expect("bounded toml excerpt");
    assert!(toml_excerpt.byte_offset() > 0);
    assert_eq!(
        toml_excerpt.leading_context(),
        &LeadingContext::TomlTripleQuote {
            key: "token".to_owned(),
            delim: b'"',
        }
    );

    // Truncated pretty-printed JSON array stays LeadingContext::Clean.
    let json_array = indoc! {r#"
        {
          "items": [
            "one_padding",
            "two_padding",
            "three_padding",
            "bad"
          ]
        }
    "#};
    let arr_bad = json_array.find("bad").unwrap();
    let arr_span = arr_bad..(arr_bad + 3);
    let arr_excerpt = SourceExcerpt::extract(json_array, 0, slice::from_ref(&arr_span), 48)
        .expect("bounded array excerpt");
    assert!(arr_excerpt.byte_offset() > 0);
    assert_eq!(arr_excerpt.leading_context(), &LeadingContext::Clean);
}

#[test]
fn leading_context_descends_into_nested_yaml_mapping_block_scalars() {
    let nested_yaml = indoc! {r#"
        db:
          password: |
            line_one_padding_text
            line_two_padding_text
            nested_colons: still_secret_scalar
          port: "bad"
    "#};
    let bad_pos = nested_yaml.find("bad").unwrap();
    let bad_span = bad_pos..(bad_pos + 3);
    let excerpt = SourceExcerpt::extract(nested_yaml, 0, slice::from_ref(&bad_span), 52)
        .expect("bounded nested yaml excerpt");
    assert!(excerpt.byte_offset() > 0);
    assert_eq!(
        excerpt.leading_context(),
        &LeadingContext::YamlBlock {
            key: "password".to_owned(),
            key_indent: 2,
        }
    );
}
