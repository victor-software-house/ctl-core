//! End-to-end integration tests for `ctl_core::diagnostic`: `App` dispatch,
//! `ErrorBody` JSON envelope parity, `DiagnosticFormatter` localization,
//! `InputError` source-span snippets, control/bidi escape neutralization, and
//! secret field redaction.

#![cfg(all(feature = "app", feature = "input"))]

use std::{iter, num::NonZeroU8, process::Output, thread};

use anyhow::Error as AnyhowError;
use ctl_core::{
    diagnostic::DiagnosticError,
    input::{Input, JSON, TOML, YAML},
    prelude::*,
    validate::cannot_be_empty,
};
use ctl_fixture::assert_no_ansi_bytes;
use garde::Validate;
use indoc::formatdoc;
use insta::assert_snapshot;
use rstest::rstest;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::common::child::{self, Scope};

#[derive(Parser)]
#[command(name = "toy", version = "1.0.0", about = "Diagnostic demo CLI")]
struct Cli {
    #[command(flatten)]
    output: OutputArgs,
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Clone, Copy, Subcommand)]
enum Cmd {
    /// Emit a direct structured Diagnostic.
    Direct,
    /// Emit a compact Diagnostic without source lines.
    Compact,
    /// Emit a localized Diagnostic via a custom `DiagnosticFormatter`.
    Localized,
    /// Parse an invalid TOML config with source context enabled.
    BadToml,
    /// Parse an invalid TOML config containing raw ANSI and bidi escapes.
    EscapeInput,
    /// Validate a TOML config whose secret fields fail schema checks.
    SecretRedact,
    /// Parse a malformed TOML secret line with empty problem field.
    SecretParse,
    /// Parse a single-line JSON config containing an adjacent secret key.
    SecretJsonContext,
    /// Parse an oversized minified JSON line whose excerpt starts mid-secret.
    SecretMinifiedJson,
    /// Parse a YAML config with block-scalar and unquoted comma/brace secrets.
    SecretYamlMultiline,
    /// Emit a `DiagnosticError` wrapped in `anyhow` with a `CommandError` exit.
    WrappedError,
}

#[derive(Debug, Deserialize, Validate)]
struct SecretConfig {
    #[garde(length(min = 1))]
    host: String,
    #[garde(custom(cannot_be_empty("must be a non-empty token")), length(min = 32))]
    token: String,
    #[garde(custom(cannot_be_empty("must be a non-empty key")), length(min = 16))]
    custom_secret: String,
}

#[derive(Deserialize, Validate)]
struct NetConfig {
    #[garde(length(min = 1))]
    host: String,
    #[garde(range(min = 1))]
    port: u16,
}

#[derive(Serialize)]
struct OkReply {
    ok: bool,
}

impl Present for OkReply {
    fn present(&self) -> Document {
        Document::new().paragraph("ok")
    }
}

struct CustomFormatter;

impl DiagnosticFormatter for CustomFormatter {
    fn format(&self, diagnostic: Diagnostic) -> Diagnostic {
        match diagnostic.code() {
            "ctl.input.unknown_key" => diagnostic
                .with_title("custom localized unknown key title")
                .with_helps(["custom localized recovery step"]),
            _ => diagnostic,
        }
    }
}

fn build_direct_diagnostic() -> Diagnostic {
    let source = indoc! {r#"
        [server]
        host = "127.0.0.1"
        prot = 8080
    "#};
    Diagnostic::builder()
        .severity(Severity::Error)
        .code("ctl.input.unknown_key")
        .title("unknown key `prot`")
        .exit_code(NonZeroU8::MIN.saturating_add(1))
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
                .field("server.prot")
                .label("not a valid key")
                .build(),
        )
        .note("allowed keys: host, port")
        .help("rename `prot` to `port`")
        .build()
}

fn run_app(args: &[&str]) -> ExitCode {
    let is_compact = args.contains(&"compact");
    let is_localized = args.contains(&"localized");
    let mut app = App::<Cli>::new("toy")
        .view(|cli| cli.output.view())
        .fallback_width(Some(80))
        .secret_fields(SecretFieldMatcher::default().with_field("custom_secret"));
    if is_compact {
        app = app.diagnostic_config(DiagnosticRenderConfig::compact().with_width(80));
    } else {
        app = app.diagnostic_config(DiagnosticRenderConfig::new().with_width(80));
    }
    if is_localized {
        app = app.diagnostic_formatter(CustomFormatter);
    }

    app.run_from(iter::once("toy").chain(args.iter().copied()), |cli| {
        dispatch(cli.command)
    })
}

fn dispatch(command: Cmd) -> Result<OkReply, AnyhowError> {
    match command {
        Cmd::Direct | Cmd::Compact | Cmd::Localized => {
            Err(AnyhowError::new(build_direct_diagnostic()))
        }
        Cmd::BadToml => {
            let text = indoc! {r#"
                host = "127.0.0.1"
                port = "eighty"
            "#};
            let _: NetConfig = Input::new_with_format("config.toml", text, &TOML)
                .with_source_context()
                .parse()?;
            Ok(OkReply { ok: true })
        }
        Cmd::EscapeInput => {
            let esc = '\x1b';
            let rlo = '\u{202e}';
            let text = formatdoc! {r#"
                host = "ok{esc}[31m{rlo}"
                token = "ghp_super_secret_123"
                custom_secret = "sk_live_hidden"
            "#};
            let _: SecretConfig = Input::new_with_format("secrets.toml", text, &TOML)
                .with_source_context()
                .load()?;
            Ok(OkReply { ok: true })
        }
        Cmd::SecretRedact => {
            let text = indoc! {r#"
                host = "127.0.0.1"
                token = "ghp_super_secret_123"
                custom_secret = "sk_live_hidden"
            "#};
            let _: SecretConfig = Input::new_with_format("secrets.toml", text, &TOML)
                .with_source_context()
                .load()?;
            Ok(OkReply { ok: true })
        }
        Cmd::SecretParse => {
            let text = indoc! {r#"
                token = "ghp_unterminated_secret_999
            "#};
            let _: SecretConfig = Input::new_with_format("secrets.toml", text, &TOML)
                .with_source_context()
                .parse()?;
            Ok(OkReply { ok: true })
        }
        Cmd::SecretJsonContext => {
            let text = r#"{"host": "127.0.0.1", "api_key": "sk_live_inline_999", "port": "bad"}"#;
            let _: NetConfig = Input::new_with_format("config.json", text, &JSON)
                .with_source_context()
                .parse()?;
            Ok(OkReply { ok: true })
        }
        Cmd::SecretMinifiedJson => {
            let secret = "S".repeat(120);
            let text =
                format!(r#"{{"host":"127.0.0.1","api_key":"sk_live_{secret}","port":"bad"}}"#);
            let _: NetConfig = Input::new_with_format("minified.json", text, &JSON)
                .source_context_bytes(64)
                .parse()?;
            Ok(OkReply { ok: true })
        }
        Cmd::SecretYamlMultiline => {
            let text = indoc! {r#"
                host: ""
                password: abc,def
                token: a{b}c
                private_key: |
                  synthetic-block-line-1
                  synthetic-block-line-2
                port: 0
            "#};
            let _: NetConfig = Input::new_with_format("secrets.yaml", text, &YAML)
                .with_source_context()
                .load()?;
            Ok(OkReply { ok: true })
        }
        Cmd::WrappedError => {
            let wrapped = AnyhowError::new(DiagnosticError::from(build_direct_diagnostic()))
                .context(
                    CommandError::new("wrapped diagnostic")
                        .exit_code(NonZeroU8::MIN.saturating_add(2)),
                );
            Err(wrapped)
        }
    }
}

const CHILD: Scope = Scope::new("CTL_CORE_DIAGNOSTICS_CHILD", "diagnostics");

fn current_test_suffix() -> String {
    let full = thread::current().name().unwrap_or_default().to_owned();
    full.strip_prefix("diagnostics::")
        .unwrap_or(&full)
        .to_owned()
}

fn spawn_case(args: &[&str], env: &[(&str, &str)], expected_code: u8) -> Option<Output> {
    let suffix = current_test_suffix();
    let Some(output) = child::in_child(CHILD, &suffix, env) else {
        assert_eq!(
            child::case(|| run_app(args)),
            ExitCode::from(expected_code),
            "unexpected exit code for {args:?}"
        );
        return None;
    };
    Some(output)
}

#[rstest]
#[case::direct_plain("direct_plain", &["direct", "--format", "pretty", "--color", "never"], &[], 2)]
#[case::compact_plain("compact_plain", &["compact", "--format", "pretty", "--color", "never"], &[], 2)]
#[case::localized_plain("localized_plain", &["localized", "--format", "pretty", "--color", "never"], &[], 2)]
#[case::bad_toml_plain("bad_toml_plain", &["bad-toml", "--format", "pretty", "--color", "never"], &[], 2)]
#[case::escape_input_plain("escape_input_plain", &["escape-input", "--format", "pretty", "--color", "never"], &[], 2)]
#[case::secret_redact_plain("secret_redact_plain", &["secret-redact", "--format", "pretty", "--color", "never"], &[], 2)]
#[case::secret_parse_plain("secret_parse_plain", &["secret-parse", "--format", "pretty", "--color", "never"], &[], 2)]
#[case::secret_json_context_plain("secret_json_context_plain", &["secret-json-context", "--format", "pretty", "--color", "never"], &[], 2)]
#[case::secret_minified_json_plain("secret_minified_json_plain", &["secret-minified-json", "--format", "pretty", "--color", "never"], &[], 2)]
#[case::secret_yaml_multiline_plain("secret_yaml_multiline_plain", &["secret-yaml-multiline", "--format", "pretty", "--color", "never"], &[], 2)]
#[case::wrapped_error_plain("wrapped_error_plain", &["wrapped-error", "--format", "pretty", "--color", "never"], &[], 3)]
fn app_renders_plain_diagnostics_and_sanitizes_secrets(
    #[case] name: &str,
    #[case] args: &[&str],
    #[case] env: &[(&str, &str)],
    #[case] expected_code: u8,
) {
    let Some(output) = spawn_case(args, env, expected_code) else {
        return;
    };
    assert_eq!(child::case_stdout(&output), "");
    assert_no_ansi_bytes("stderr", &output.stderr);
    let stderr = String::from_utf8(output.stderr).expect("utf8 stderr");
    assert!(
        stderr.chars().all(|ch| {
            (!ch.is_control() || matches!(ch, '\n' | '\t'))
                && !matches!(ch, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        }),
        "diagnostic stderr leaked raw control or bidi override characters: {stderr}"
    );
    assert_snapshot!(format!("app_diag_{name}"), stderr);
}

#[test]
fn app_renders_styled_diagnostic_under_clicolor_force() {
    let Some(output) = spawn_case(
        &["direct", "--format", "pretty"],
        &[("CLICOLOR_FORCE", "1")],
        2,
    ) else {
        return;
    };
    assert_eq!(child::case_stdout(&output), "");
    let stderr = String::from_utf8(output.stderr).expect("utf8 stderr");
    assert!(
        stderr.contains('\x1b'),
        "CLICOLOR_FORCE=1 should emit styled ANSI sequences"
    );
    assert_snapshot!("app_diag_direct_styled", stderr);
}

#[test]
fn app_renders_colorless_diagnostic_when_piped_default_format() {
    let Some(output) = spawn_case(&["bad-toml"], &[("CLICOLOR_FORCE", "1")], 2) else {
        return;
    };
    assert_eq!(child::case_stdout(&output), "");
    assert_no_ansi_bytes("stderr", &output.stderr);
    let stderr = String::from_utf8(output.stderr).expect("utf8 stderr");
    assert_snapshot!("app_diag_bad_toml_plain", stderr);
}

#[rstest]
#[case::direct_json("direct_json", &["direct", "--json"], 2)]
#[case::localized_json("localized_json", &["localized", "--json"], 2)]
#[case::bad_toml_json("bad_toml_json", &["bad-toml", "--json"], 2)]
fn app_emits_structured_json_envelope_for_diagnostics(
    #[case] name: &str,
    #[case] args: &[&str],
    #[case] expected_code: u8,
) {
    let Some(output) = spawn_case(args, &[("CLICOLOR_FORCE", "1")], expected_code) else {
        return;
    };
    assert_eq!(child::case_stdout(&output), "");
    assert_no_ansi_bytes("stderr", &output.stderr);
    let stderr = String::from_utf8(output.stderr).expect("utf8 stderr");
    let json: Value = serde_json::from_str(&stderr).expect("valid JSON envelope");
    let pretty = serde_json::to_string_pretty(&json).expect("pretty JSON envelope");
    assert_snapshot!(format!("app_diag_{name}"), pretty);
}

#[rstest]
#[case::direct_markdown("direct_markdown", &["direct", "--format", "markdown"], 2)]
#[case::bad_toml_markdown("bad_toml_markdown", &["bad-toml", "--format", "markdown"], 2)]
fn app_emits_semantic_markdown_for_diagnostics(
    #[case] name: &str,
    #[case] args: &[&str],
    #[case] expected_code: u8,
) {
    let Some(output) = spawn_case(args, &[("CLICOLOR_FORCE", "1")], expected_code) else {
        return;
    };
    assert_eq!(child::case_stdout(&output), "");
    assert_no_ansi_bytes("stderr", &output.stderr);
    let stderr = String::from_utf8(output.stderr).expect("utf8 stderr");
    assert_snapshot!(format!("app_diag_{name}"), stderr);
}
