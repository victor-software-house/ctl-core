use std::{num::NonZeroU8, ops::Range};

use indoc::{formatdoc, indoc};
use insta::assert_snapshot;
use rstest::rstest;

#[cfg(feature = "app")]
use super::DiagnosticError;
use super::{
    BuiltinError, DefaultDiagnosticFormatter, Diagnostic, DiagnosticConfigError, DiagnosticDecor,
    DiagnosticFormatter, DiagnosticRenderConfig, DiagnosticStyle, HyperlinkSetting, IntoDiagnostic,
    LabeledSpan, SecretFieldMatcher, Severity, SourceText, SpanRole, SpanVisibility,
    render_diagnostic,
    sanitize::{LeadingTruncation, SanitizedSource, sanitize_text},
};
#[cfg(feature = "app")]
use crate::app::CommandError;
use crate::{
    color::ColorMode,
    document::{MarkdownOptions, Text, text},
};

fn sample_diagnostic() -> Diagnostic {
    let source = indoc! {r#"
        [server]
        host = "127.0.0.1"
        prot = 8080 # listening port for the primary internal service
    "#};
    Diagnostic::builder()
        .severity(Severity::Error)
        .code("ctl.input.unknown_key")
        .title("unknown configuration key `prot`")
        .source(
            SourceText::builder()
                .name("config.toml")
                .text(source)
                .build(),
        )
        .span(
            LabeledSpan::builder()
                .source("config.toml")
                .range(28..32)
                .role(SpanRole::Primary)
                .field("server.prot")
                .label("not a recognized key")
                .build(),
        )
        .span(
            LabeledSpan::builder()
                .source("config.toml")
                .range(0..8)
                .role(SpanRole::Secondary)
                .label("in section `[server]`")
                .build(),
        )
        .note("allowed keys: host, port")
        .help("rename `prot` to `port` or remove the unknown key")
        .build()
}

#[test]
fn diagnostic_fields_and_defaults_are_structurally_accessible() {
    let diag = sample_diagnostic();
    assert_eq!(diag.severity(), Severity::Error);
    assert_eq!(diag.code(), "ctl.input.unknown_key");
    assert_eq!(
        diag.title().plain_text(),
        "unknown configuration key `prot`"
    );
    assert_eq!(diag.exit_code(), NonZeroU8::MIN);
    assert_eq!(diag.spans().len(), 2);
    assert_eq!(diag.notes(), [Text::plain("allowed keys: host, port")]);
    assert_eq!(
        diag.helps(),
        [Text::plain(
            "rename `prot` to `port` or remove the unknown key"
        )]
    );
    assert_eq!(
        DiagnosticConfigError::non_zero_exit(0),
        Err(DiagnosticConfigError::ZeroExitCode)
    );
    assert_eq!(
        DiagnosticConfigError::non_zero_exit(2),
        Ok(NonZeroU8::new(2).unwrap())
    );
}

#[rstest]
#[case::plain_width_80(
    "plain_width_80",
    DiagnosticRenderConfig::new()
        .with_color(ColorMode::Never)
        .with_width(80)
)]
#[case::plain_width_40(
    "plain_width_40",
    DiagnosticRenderConfig::new()
        .with_color(ColorMode::Never)
        .with_width(40)
)]
#[case::ascii_width_80(
    "ascii_width_80",
    DiagnosticRenderConfig::new()
        .with_color(ColorMode::Never)
        .with_decor(DiagnosticDecor::Ascii)
        .with_width(80)
)]
#[case::compact_plain(
    "compact_plain",
    DiagnosticRenderConfig::compact()
        .with_color(ColorMode::Never)
        .with_width(80)
)]
#[case::no_graphics_plain(
    "no_graphics_plain",
    DiagnosticRenderConfig::new()
        .with_style(DiagnosticStyle::NoGraphics)
        .with_color(ColorMode::Never)
        .with_width(80)
)]
fn renders_plain_diagnostic_modes(#[case] name: &str, #[case] config: DiagnosticRenderConfig) {
    let rendered = render_diagnostic(&sample_diagnostic(), config);
    assert!(
        !rendered.contains('\x1b'),
        "plain render must contain zero ANSI escapes"
    );
    assert_snapshot!(format!("diagnostic_{name}"), rendered);
}

#[test]
fn renders_styled_diagnostic_with_theme_at_width_80() {
    let config = DiagnosticRenderConfig::new()
        .with_color(ColorMode::Always)
        .with_width(80);
    let rendered = render_diagnostic(&sample_diagnostic(), config);
    assert!(
        rendered.contains('\x1b'),
        "styled render must emit ANSI escapes"
    );
    assert_snapshot!("diagnostic_styled_width_80", rendered);
}

#[test]
fn builtin_error_catalog_loads_from_declarative_toml() {
    let parse = BuiltinError::by_code("ctl.input.parse").unwrap();
    assert_eq!(parse.code(), "ctl.input.parse");
    assert_eq!(parse.parsed_severity(), Severity::Error);
    assert_eq!(parse.parsed_exit_code(), NonZeroU8::new(2).unwrap());
    assert!(BuiltinError::by_code("ctl.unknown.code").is_none());

    let empty_title = Diagnostic::builder()
        .code("ctl.input.validate")
        .title("")
        .build();
    let formatted = DefaultDiagnosticFormatter.format(empty_title);
    assert_eq!(
        formatted.title().plain_text(),
        "input document failed validation"
    );
    assert_eq!(
        formatted.helps(),
        [Text::plain(
            "update the highlighted fields to satisfy the schema"
        )]
    );
}

struct PortugueseFormatter;

impl DiagnosticFormatter for PortugueseFormatter {
    fn format(&self, diagnostic: Diagnostic) -> Diagnostic {
        match diagnostic.code() {
            "ctl.input.unknown_key" => diagnostic
                .with_title("chave de configuração desconhecida `prot`")
                .with_helps(["renomeie `prot` para `port`"]),
            _ => diagnostic,
        }
    }
}

#[test]
fn custom_formatter_localizes_terminal_and_json_envelope() {
    let localized = PortugueseFormatter.format(sample_diagnostic());
    let rendered = render_diagnostic(
        &localized,
        DiagnosticRenderConfig::new()
            .with_color(ColorMode::Never)
            .with_width(80),
    );
    assert_snapshot!("diagnostic_custom_formatter_plain", rendered);

    let body = localized.to_error_body("toy");
    assert_eq!(body.code.as_deref(), Some("ctl.input.unknown_key"));
    assert_eq!(body.message, "chave de configuração desconhecida `prot`");
    assert_eq!(body.problems.len(), 2);
    assert_eq!(body.problems[0].line, Some(3));
    assert_eq!(body.problems[0].column, Some(1));
}

#[test]
fn sanitizes_control_bidi_and_redacts_secret_spans() {
    let esc = '\x1b';
    let rlo = '\u{202e}';
    let raw_source = formatdoc! {r#"
        auth:
          token: "{esc}[31mghp_live_secret{rlo}{esc}[0m"
    "#};
    let start = raw_source.find('"').unwrap();
    let end = raw_source.rfind('"').unwrap() + 1;

    let diag = Diagnostic::builder()
        .code("ctl.input.validate")
        .title(format!("invalid {esc}[31mtoken{esc}[0m{rlo}"))
        .source(
            SourceText::builder()
                .name("secrets.yaml")
                .text(raw_source)
                .build(),
        )
        .span(
            LabeledSpan::builder()
                .source("secrets.yaml")
                .range(start..end)
                .field("auth.token")
                .label("token contains disallowed characters")
                .visibility(SpanVisibility::Redacted)
                .build(),
        )
        .build();

    let rendered = render_diagnostic(
        &diag,
        DiagnosticRenderConfig::new()
            .with_color(ColorMode::Never)
            .with_width(80),
    );
    assert!(
        rendered.chars().all(|ch| {
            (!ch.is_control() || matches!(ch, '\n' | '\t'))
                && !matches!(ch, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        }),
        "sanitized render must emit zero raw control or bidi override chars"
    );
    assert_snapshot!("diagnostic_sanitized_and_redacted", rendered);

    assert_eq!(
        sanitize_text(&format!("a{esc}[31mb{rlo}c")),
        r"a\u{1b}[31mb\u{202e}c"
    );

    let matcher = SecretFieldMatcher::default().with_field("signing_cert");
    assert!(matcher.is_secret("auth.token"));
    assert!(matcher.is_secret("servers[0].api_key"));
    assert!(matcher.is_secret("tls.signing_cert"));
    assert!(!matcher.is_secret("server.port"));
    assert!(!matcher.is_secret(""));
    assert!(!SecretFieldMatcher::empty().is_secret("auth.token"));
    let empty: [Range<usize>; 0] = [];
    assert_eq!(
        SecretFieldMatcher::empty().redact_value_ranges(r#"token = "x""#),
        empty
    );
    assert_eq!(matcher.redact_value_ranges(""), empty);
}

#[rstest]
#[case::input_parse("ctl.input.parse", 2)]
#[case::input_validate("ctl.input.validate", 2)]
#[case::input_io("ctl.input.io", 1)]
#[case::usage_parse("ctl.usage.parse", 2)]
#[case::command_failed("ctl.command.failed", 1)]
fn builtin_error_catalog_resolves_every_known_code(#[case] code: &str, #[case] expected_exit: u8) {
    let entry = BuiltinError::by_code(code).expect("known catalog code");
    assert_eq!(entry.code(), code);
    assert_eq!(entry.parsed_exit_code().get(), expected_exit);
    assert_eq!(entry.parsed_severity(), Severity::Error);
}

#[test]
fn diagnostic_config_defaults_unknown_formatter_and_into_diagnostic_work() {
    let default_cfg = DiagnosticRenderConfig::default();
    assert_eq!(default_cfg, DiagnosticRenderConfig::new());
    assert_eq!(default_cfg.resolved_width(), 80);
    assert_eq!(default_cfg.with_width(0).resolved_width(), 80);

    let diag = sample_diagnostic();
    let cloned = diag.clone().into_diagnostic();
    assert_eq!(cloned, diag);

    let passthrough = DefaultDiagnosticFormatter.format(diag.clone());
    assert_eq!(passthrough, diag);

    let auto_rendered = render_diagnostic(
        &diag,
        DiagnosticRenderConfig::new()
            .with_color(ColorMode::Auto)
            .with_hyperlinks(HyperlinkSetting::Disabled)
            .with_width(80),
    );
    assert_ne!(auto_rendered, "");
}

#[rstest]
#[case::warning(Severity::Warning)]
#[case::note(Severity::Note)]
#[case::help(Severity::Help)]
fn renders_all_severities_orphan_spans_causes_and_urls(#[case] severity: Severity) {
    let diag = Diagnostic::builder()
        .severity(severity)
        .code("ctl.demo.sample")
        .title("sample advisory message")
        .url("https://example.test/docs/sample")
        .span(
            LabeledSpan::builder()
                .source("missing.toml")
                .line(4)
                .column(2)
                .label("origin without source text")
                .build(),
        )
        .cause("underlying transport reset")
        .note("checked default profile")
        .help("retry with explicit config")
        .build();

    let plain_full = render_diagnostic(
        &diag,
        DiagnosticRenderConfig::new()
            .with_color(ColorMode::Never)
            .with_width(80),
    );
    assert_snapshot!(format!("diagnostic_severity_{severity}_full"), plain_full);

    let styled_full = render_diagnostic(
        &diag,
        DiagnosticRenderConfig::new()
            .with_color(ColorMode::Always)
            .with_width(80),
    );
    assert_ne!(
        styled_full, plain_full,
        "styled render must differ from plain"
    );

    let styled_compact = render_diagnostic(
        &diag,
        DiagnosticRenderConfig::compact()
            .with_color(ColorMode::Always)
            .with_width(80),
    );
    let plain_compact = render_diagnostic(
        &diag,
        DiagnosticRenderConfig::compact()
            .with_color(ColorMode::Never)
            .with_width(80),
    );
    assert_ne!(
        styled_compact, plain_compact,
        "styled compact render must differ from plain"
    );
    assert_snapshot!(
        format!("diagnostic_severity_{severity}_compact"),
        plain_compact
    );

    let body = diag.to_error_body("toy");
    assert_eq!(body.causes, ["underlying transport reset"]);
    assert_eq!(body.problems[0].line, Some(4));
    assert_eq!(body.problems[0].column, Some(2));
}

#[cfg(feature = "app")]
#[test]
fn diagnostic_bridges_command_error_and_diagnostic_error() {
    let diag = sample_diagnostic();
    let wrapped = DiagnosticError::from(diag.clone());
    assert_eq!(wrapped.to_string(), diag.title().plain_text());
    let unwrapped: Diagnostic = wrapped.into();
    assert_eq!(unwrapped, diag);

    let cmd_err = CommandError::new("remote rejected ref").code("push_rejected");
    let from_ref = Diagnostic::from(&cmd_err);
    let from_owned = Diagnostic::from(cmd_err);
    assert_eq!(from_ref, from_owned);
    assert_eq!(from_ref.code(), "push_rejected");
    assert_eq!(from_ref.title().plain_text(), "remote rejected ref");
}

fn semantic_sample_diagnostic() -> Diagnostic {
    let source = indoc! {r#"
        #[derive(Serialize, bok::EnumStr)]
        #[serde(rename_all = "kebab-case")]
        pub enum Mode { Fast, Safe }
    "#};
    Diagnostic::builder()
        .severity(Severity::Error)
        .code("rust.no_duplicate_serde_bok")
        .url("https://example.test/rules/no-duplicate-serde-bok")
        .title(text! {
            "replace duplicate " code("#[serde(...)]") " with " strong("single-source") " "
            code("#[bok(serde)]")
        })
        .source(
            SourceText::builder()
                .name("src/mode.rs")
                .text(source)
                .build(),
        )
        .span(
            LabeledSpan::builder()
                .source("src/mode.rs")
                .range(35..70)
                .role(SpanRole::Primary)
                .label(text! {
                    "remove redundant " code("#[serde(...)]") " attribute"
                })
                .build(),
        )
        .note(text! {
            "see " link("https://example.test/docs/enum-str", "EnumStr docs") " for options"
        })
        .help(text! {
            "derive " code("bok::EnumStr") " with " code("#[bok(serde)]") " instead of "
            em("duplicating") " serde attributes"
        })
        .build()
}

#[rstest]
#[case::styled_full(
    "styled_full",
    DiagnosticRenderConfig::new()
        .with_color(ColorMode::Always)
        .with_width(80),
    true
)]
#[case::styled_compact(
    "styled_compact",
    DiagnosticRenderConfig::compact()
        .with_color(ColorMode::Always)
        .with_width(80),
    true
)]
#[case::plain(
    "plain",
    DiagnosticRenderConfig::new()
        .with_color(ColorMode::Never)
        .with_width(80),
    false
)]
fn semantic_text_diagnostic_renders_terminal_modes(
    #[case] name: &str,
    #[case] config: DiagnosticRenderConfig,
    #[case] expect_ansi: bool,
) {
    let rendered = render_diagnostic(&semantic_sample_diagnostic(), config);
    assert_eq!(
        rendered.contains('\x1b'),
        expect_ansi,
        "unexpected ANSI presence for {name}"
    );
    assert_snapshot!(format!("diagnostic_semantic_{name}"), rendered);
}

#[test]
fn semantic_text_diagnostic_projects_markdown_and_json() {
    let diag = semantic_sample_diagnostic();
    let markdown = diag.to_markdown();
    assert!(
        !markdown.contains('\x1b'),
        "markdown diagnostic must emit zero ANSI sequences"
    );
    assert_snapshot!("diagnostic_semantic_markdown", markdown);

    let body = diag.to_error_body("toy");
    assert_eq!(
        body.message,
        "replace duplicate #[serde(...)] with single-source #[bok(serde)]"
    );
    assert_eq!(
        body.problems[0].message,
        "remove redundant #[serde(...)] attribute"
    );
}

#[test]
fn diagnostic_to_markdown_redacts_secrets_and_sanitizes_control_chars() {
    let esc = '\x1b';
    let raw = formatdoc! {r#"
        token = "{esc}[31mghp_live_secret{esc}[0m"
    "#};
    let start = raw.find('"').unwrap();
    let end = raw.rfind('"').unwrap() + 1;
    let diag = Diagnostic::builder()
        .code("ctl.input.validate")
        .title(text! { "invalid " code("auth.token") " value" })
        .source(SourceText::builder().name("secrets.toml").text(raw).build())
        .span(
            LabeledSpan::builder()
                .source("secrets.toml")
                .range(start..end)
                .visibility(SpanVisibility::Redacted)
                .label(text! { "secret failed " code("min_len") })
                .build(),
        )
        .build();
    let md = diag.to_markdown();
    assert!(!md.contains('\x1b'), "ANSI leaked into markdown");
    assert_snapshot!("diagnostic_secret_redacted_markdown", md);
}

#[test]
fn secret_matcher_redacts_toml_yaml_inline_json_and_unterminated_values() {
    let matcher = SecretFieldMatcher::default().with_field("custom_secret");
    let raw = indoc! {r#"
        # comment token = "ignored"
        host = "127.0.0.1"
        token = "ghp_unterminated
        "api_key": "sk_live_abc", "port": "bad"
        - custom_secret: yaml_hidden_val
    "#};
    let ranges = matcher.redact_value_ranges(raw);
    assert_eq!(ranges.len(), 3);
    let diag = Diagnostic::builder()
        .code("ctl.input.parse")
        .title("malformed config")
        .source(
            SourceText::builder()
                .name("mixed.cfg")
                .text(raw)
                .redacted_ranges(ranges)
                .build(),
        )
        .span(
            LabeledSpan::builder()
                .source("mixed.cfg")
                .range(raw.find("bad").unwrap()..(raw.find("bad").unwrap() + 3))
                .label("expected integer")
                .build(),
        )
        .build();
    let rendered = render_diagnostic(
        &diag,
        DiagnosticRenderConfig::new()
            .with_color(ColorMode::Never)
            .with_width(80),
    );
    assert_snapshot!("diagnostic_secret_scan_redacted", rendered);
}

#[test]
fn secret_matcher_redacts_multiline_yaml_toml_and_unquoted_scalars() {
    let matcher = SecretFieldMatcher::default();
    let raw = indoc! {r#"
        password: abc,def
        token: a{b}c
        "password": quoted_abc,def
        "token": quoted_a{b}c
        private_key: |-
          synthetic-block-line-1
          synthetic-block-line-2
          synthetic-block-line-3
        auth_token: # rotated
          indented_next_line_secret
        access_key = """
        line_one_secret
        line_two_secret
        """
        creds = { api_key = "sk_inline_table", host = "127.0.0.1" }
        port: "bad"
    "#};
    let ranges = matcher.redact_value_ranges(raw);
    let sanitized = SanitizedSource::from_raw(raw, &ranges).text;
    assert_snapshot!("diagnostic_secret_multiline_and_unquoted", sanitized);
}

#[test]
fn secret_matcher_redacts_quoted_key_non_json_plain_scalars_and_keeps_json_flow() {
    let matcher = SecretFieldMatcher::default();
    let raw = indoc! {r#"
        "password": 123,456
        "token": nullish,tail_secret
        "secret": -abc,def
        "password": 123, {
        "host": 8080, "api_key": "sk_live_inline", "port": "bad"
        "id": 1}, "token": "sk_live_after_brace"
        "id": 1}, {"password": "sk_live_next_obj"}
        "id": 1], "token": "sk_live_after_bracket"
        "password": 123,
    "#};
    let ranges = matcher.redact_value_ranges(raw);
    let sanitized = SanitizedSource::from_raw(raw, &ranges).text;
    assert_eq!(
        sanitized,
        indoc! {r#"
            "password": <redacted>
            "token": <redacted>
            "secret": <redacted>
            "password": <redacted>
            "host": 8080, "api_key": <redacted>, "port": "bad"
            "id": 1}, "token": <redacted>
            "id": 1}, {"password": <redacted>}
            "id": 1], "token": <redacted>
            "password": <redacted>,
        "#}
    );
}

#[test]
fn secret_matcher_redacts_truncated_mid_line_and_mid_document_excerpts() {
    let matcher = SecretFieldMatcher::default();

    let mid_line = r#"live_tail_with,comma","api_key":"sk_2","port":"bad"}"#;
    let mid_ranges = matcher.redact_excerpt_ranges(mid_line, LeadingTruncation::MidLine);
    let mid_diag = Diagnostic::builder()
        .code("ctl.input.parse")
        .title("invalid port")
        .source(
            SourceText::builder()
                .name("minified.json")
                .text(mid_line)
                .redacted_ranges(mid_ranges)
                .build(),
        )
        .span(
            LabeledSpan::builder()
                .source("minified.json")
                .range(mid_line.find("bad").unwrap()..(mid_line.find("bad").unwrap() + 3))
                .label("expected integer")
                .build(),
        )
        .build();
    let mid_rendered = render_diagnostic(
        &mid_diag,
        DiagnosticRenderConfig::new()
            .with_color(ColorMode::Never)
            .with_width(80),
    );
    assert_snapshot!("diagnostic_secret_truncated_mid_line", mid_rendered);

    let mid_doc = indoc! {r#"
          MIIEvQIBADANBg==
          synthetic-orphan-secret-line-2
        port: "bad"
    "#};
    let doc_ranges =
        matcher.redact_excerpt_ranges(mid_doc, LeadingTruncation::YamlBlock { key_indent: 0 });
    let doc_sanitized = SanitizedSource::from_raw(mid_doc, &doc_ranges).text;
    assert_snapshot!("diagnostic_secret_truncated_mid_doc", doc_sanitized);

    let toml_mid = indoc! {r#"
        abc=def
        tail_secret"""
        port = "bad"
    "#};
    let toml_ranges =
        matcher.redact_excerpt_ranges(toml_mid, LeadingTruncation::TomlTripleQuote { delim: b'"' });
    let toml_sanitized = SanitizedSource::from_raw(toml_mid, &toml_ranges).text;
    assert_snapshot!("diagnostic_secret_truncated_toml_multiline", toml_sanitized);

    // Clean mid-document boundary (e.g. pretty-printed JSON array or YAML
    // sequence) must NOT falsely redact array elements.
    let array_slice = indoc! {r#"
          "bad",
          80,
          - item_value
    "#};
    assert_eq!(
        matcher.redact_excerpt_ranges(array_slice, LeadingTruncation::None),
        Vec::<Range<usize>>::new()
    );
}

#[test]
fn markdown_diagnostic_bounds_source_excerpt_to_annotated_window() {
    let raw: String = (1..=60).fold(String::new(), |mut acc, n| {
        use std::fmt::Write as _;
        let _ = writeln!(acc, "line_{n:02} = {n}");
        acc
    });
    let target = "line_30 = 30";
    let start = raw.find(target).unwrap();
    let diag = Diagnostic::builder()
        .code("ctl.config.invalid")
        .title("invalid setting")
        .source(SourceText::builder().name("large.toml").text(&raw).build())
        .span(
            LabeledSpan::builder()
                .source("large.toml")
                .range(start..(start + target.len()))
                .label("bad value")
                .build(),
        )
        .build();
    assert_eq!(
        diag.to_markdown(),
        indoc! {r"
            **error**[`ctl.config.invalid`]: invalid setting

            `large.toml:30:1`

            ```
            line_28 = 28
            line_29 = 29
            line_30 = 30
            line_31 = 31
            line_32 = 32
            ```

            - `large.toml:30:1`: bad value
        "}
    );

    let first_target = "line_05 = 5";
    let second_target = "line_50 = 50";
    let first_start = raw.find(first_target).unwrap();
    let second_start = raw.find(second_target).unwrap();
    let multi = Diagnostic::builder()
        .code("ctl.config.conflict")
        .title("conflicting keys")
        .source(SourceText::builder().name("large.toml").text(&raw).build())
        .span(
            LabeledSpan::builder()
                .source("large.toml")
                .range(first_start..(first_start + first_target.len()))
                .label("first definition")
                .build(),
        )
        .span(
            LabeledSpan::builder()
                .source("large.toml")
                .range(second_start..(second_start + second_target.len()))
                .label("conflicting definition")
                .build(),
        )
        .build();
    assert_eq!(
        multi.to_markdown(),
        indoc! {r"
            **error**[`ctl.config.conflict`]: conflicting keys

            `large.toml:5:1`

            ```
            line_03 = 3
            line_04 = 4
            line_05 = 5
            line_06 = 6
            line_07 = 7
            ...
            line_48 = 48
            line_49 = 49
            line_50 = 50
            line_51 = 51
            line_52 = 52
            ```

            - `large.toml:5:1`: first definition
            - `large.toml:50:1`: conflicting definition
        "}
    );
}

#[test]
fn markdown_diagnostic_renders_orphan_spans_causes_and_custom_options() {
    let diag = Diagnostic::builder()
        .code("ctl.io.read")
        .title("failed to read config")
        .span(
            LabeledSpan::builder()
                .source("config.toml")
                .line(12)
                .column(4)
                .label("referenced here")
                .build(),
        )
        .cause("permission denied")
        .build();
    assert_eq!(
        diag.to_markdown_with(MarkdownOptions::new().aligned_tables()),
        indoc! {r"
            **error**[`ctl.io.read`]: failed to read config

            - `config.toml:12:4`: referenced here

            - **caused by**: permission denied
        "}
    );

    let matcher = SecretFieldMatcher::default().with_fields(["custom_a", "custom_b"]);
    assert!(matcher.is_secret("nested.custom_a"));
    assert!(matcher.is_secret("custom_b"));
    assert!(!matcher.is_secret("public_name"));
}
