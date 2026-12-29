use std::io::{Error as IoError, ErrorKind as IoErrorKind};

use insta::assert_snapshot;
use rstest::rstest;
use thiserror::Error;

use super::{
    Diagnostic, DiagnosticError, DiagnosticRenderConfig, DiagnosticResultExt as _, LabeledSpan,
    SourceText, render_diagnostic,
};
use crate::{
    color::ColorMode,
    document::{Role, doc, text},
};

#[derive(Debug, Error, super::Diagnostic)]
#[error("invalid port `{port}` on `{host}`")]
#[diagnostic(
    code = "demo.config.port",
    severity = error,
    exit_code = 2,
    url = "https://example.test/docs/port",
    title { "invalid port " code { #(host) ":" #(port) } },
    note { "allowed range is " code("1..=65535") },
    help { "update " code("server.port") " in " code(path) },
)]
struct DerivedPortError<'a> {
    host: &'a str,
    port: u16,
    path: &'a str,
    #[diagnostic(source_text)]
    src: SourceText,
    #[diagnostic(primary_span, label { "port " code { #(port) } " must be non-zero" })]
    span: LabeledSpan,
    #[diagnostic(error_source)]
    cause: IoError,
}

#[derive(Debug, Error, super::Diagnostic)]
enum DerivedConfigError {
    #[error("missing key `{key}` in `{file}`")]
    #[diagnostic(
        code = "demo.config.missing",
        severity = warning,
        help { "add " code(key) " to " code(file) },
    )]
    MissingKey { key: String, file: String },
    #[error(transparent)]
    #[diagnostic(transparent)]
    Direct(DiagnosticError),
}

#[derive(Clone, Copy)]
enum Mode {
    Error,
    Warning,
}

#[rstest]
fn derive_diagnostic_struct_renders_terminal_markdown_and_result_ext() {
    let raw = "port = 0\n";
    let err = DerivedPortError {
        host: "127.0.0.1",
        port: 0,
        path: "app.toml",
        src: SourceText::builder().name("app.toml").text(raw).build(),
        span: LabeledSpan::builder()
            .source("app.toml")
            .range(7..8)
            .build(),
        cause: IoError::new(IoErrorKind::InvalidInput, "zero port rejected"),
    };
    let res: Result<(), DerivedPortError<'_>> = Err(err);
    let wrapped = res.into_diagnostic_err().expect_err("wrapped diagnostic");
    let diag: Diagnostic = wrapped.into();

    assert_eq!(diag.exit_code().get(), 2);
    assert_eq!(diag.code(), "demo.config.port");
    assert_snapshot!("diagnostic_derived_struct_markdown", diag.to_markdown());
    assert_snapshot!(
        "diagnostic_derived_struct_plain",
        render_diagnostic(
            &diag,
            DiagnosticRenderConfig::new()
                .with_color(ColorMode::Never)
                .with_width(80),
        )
    );
}

#[rstest]
#[case::missing_key_display_fallback(
    "missing_key",
    DerivedConfigError::MissingKey {
        key: "token".to_owned(),
        file: "app.toml".to_owned(),
    }
)]
#[case::transparent_variant(
    "transparent",
    DerivedConfigError::Direct(DiagnosticError::from(
        Diagnostic::builder()
            .code("demo.io.read")
            .title("cannot read config")
            .build(),
    ))
)]
fn derive_diagnostic_enum_handles_display_fallback_and_transparent(
    #[case] name: &str,
    #[case] error: DerivedConfigError,
) {
    let diag: Diagnostic = error.into();
    assert_snapshot!(
        format!("diagnostic_derived_enum_{name}"),
        diag.to_markdown()
    );
}

#[rstest]
#[case::error(Mode::Error, "`src/lib.rs:12:5`: error")]
#[case::warning(Mode::Warning, "`src/lib.rs:12:5`: warning")]
fn inline_display_splice_coalesces_role_span_and_supports_at_match(
    #[case] mode: Mode,
    #[case] expected_md: &str,
) {
    let path = "src/lib.rs";
    let line = 12usize;
    let col = 5usize;
    let built = text! {
        code { #(path) ":" #(line) ":" #(col) }
        ": "
        @match mode {
            Mode::Error => { error("error") }
            Mode::Warning => { warning("warning") }
        }
    };

    assert_eq!(built.spans().len(), 3);
    assert_eq!(built.spans()[0].role(), Role::Code);
    assert_eq!(built.spans()[0].text(), "src/lib.rs:12:5");
    assert_eq!(built.to_markdown(), expected_md);

    let document = doc! {
        @match mode {
            Mode::Error => { p { error("failed") } }
            Mode::Warning => { p { warning("advisory") } }
        }
    };
    assert_eq!(document.blocks().len(), 1);
}
