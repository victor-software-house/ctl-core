use std::num::NonZeroU8;

use indoc::{formatdoc, indoc};
use insta::assert_snapshot;
use rstest::rstest;

use super::{
    BuiltinError, DefaultDiagnosticFormatter, Diagnostic, DiagnosticConfigError, DiagnosticDecor,
    DiagnosticFormatter, DiagnosticRenderConfig, DiagnosticStyle, LabeledSpan, SecretFieldMatcher,
    Severity, SourceText, SpanRole, SpanVisibility, render_diagnostic, sanitize_text,
};
use crate::color::ColorMode;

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
    assert_eq!(diag.title(), "unknown configuration key `prot`");
    assert_eq!(diag.exit_code(), NonZeroU8::MIN);
    assert_eq!(diag.spans().len(), 2);
    assert_eq!(diag.notes(), ["allowed keys: host, port"]);
    assert_eq!(
        diag.helps(),
        ["rename `prot` to `port` or remove the unknown key"]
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
    assert_eq!(formatted.title(), "input document failed validation");
    assert_eq!(
        formatted.helps(),
        ["update the highlighted fields to satisfy the schema"]
    );
}

struct PortugueseFormatter;

impl DiagnosticFormatter for PortugueseFormatter {
    fn format(&self, diagnostic: Diagnostic) -> Diagnostic {
        match diagnostic.code() {
            "ctl.input.unknown_key" => diagnostic
                .with_title("chave de configuração desconhecida `prot`")
                .with_helps(vec!["renomeie `prot` para `port`".to_owned()]),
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
}
