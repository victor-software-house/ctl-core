use std::{
    borrow::Cow,
    io::{Error as IoError, ErrorKind as IoErrorKind},
    num::NonZeroU8,
};

use indoc::indoc;
use insta::assert_snapshot;
use rstest::rstest;
use thiserror::Error;

use super::{
    Diagnostic, DiagnosticError, DiagnosticRenderConfig, DiagnosticResultExt as _, LabeledSpan,
    Severity, SourceText, dsl::assert_non_zero_exit, render_diagnostic,
};
use crate::{
    color::ColorMode,
    document::{Link, Role, Text, doc, text},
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

#[derive(Debug, Error)]
#[error("outer failure")]
struct ChainedIoError {
    #[source]
    inner: IoError,
}

#[derive(Debug, super::Diagnostic)]
#[diagnostic(
    title { "polymorphic diagnostic" },
    note { "static note" },
    help { "static help" },
    cause { "static cause" },
)]
struct PolymorphicDiagnostic<'a> {
    #[diagnostic(code)]
    code: String,
    #[diagnostic(severity)]
    severity: Severity,
    #[diagnostic(exit_code)]
    exit_code: NonZeroU8,
    #[diagnostic(url)]
    url: Option<Link>,
    #[diagnostic(source_text)]
    maybe_source: Option<SourceText>,
    #[diagnostic(source_text)]
    extra_sources: Vec<SourceText>,
    #[diagnostic(span)]
    opt_span: Option<LabeledSpan>,
    #[diagnostic(secondary_span, label { "secondary note" })]
    more_spans: Vec<LabeledSpan>,
    #[diagnostic(note)]
    owned_notes: Vec<String>,
    #[diagnostic(help)]
    cow_help: Option<Cow<'a, str>>,
    #[diagnostic(cause)]
    borrowed_cause: &'a str,
    #[diagnostic(error_source)]
    source_err: ChainedIoError,
}

#[derive(Debug, super::Diagnostic)]
#[diagnostic(code = "demo.url.str", title { "string url" })]
struct StringUrlDiagnostic<'a> {
    #[diagnostic(url)]
    raw_url: String,
    #[diagnostic(url)]
    borrowed_url: &'a str,
    #[diagnostic(note)]
    text_note: Text,
}

#[derive(Clone, Copy)]
struct Key {
    id: u8,
}

#[derive(Clone, Copy)]
enum KeyEntry {
    Active {
        id: u8,
    },
    #[expect(dead_code, reason = "keeps Active refutable in if-let test")]
    Inactive,
}

#[rstest]
fn derive_diagnostic_covers_polymorphic_adapters_and_boxed_error_accessors() {
    assert_eq!(assert_non_zero_exit(3).get(), 3);

    let diag_input = PolymorphicDiagnostic {
        code: "demo.poly".to_owned(),
        severity: Severity::Note,
        exit_code: NonZeroU8::new(4).expect("non-zero"),
        url: Some(Link::new("https://example.test/poly").expect("valid link")),
        maybe_source: Some(SourceText::builder().name("a.toml").text("a = 1\n").build()),
        extra_sources: vec![SourceText::builder().name("b.toml").text("b = 2\n").build()],
        opt_span: Some(LabeledSpan::builder().source("a.toml").range(0..1).build()),
        more_spans: vec![LabeledSpan::builder().source("b.toml").range(0..1).build()],
        owned_notes: vec!["owned note".to_owned()],
        cow_help: Some(Cow::Borrowed("borrowed help")),
        borrowed_cause: "borrowed cause",
        source_err: ChainedIoError {
            inner: IoError::new(IoErrorKind::BrokenPipe, "root io cause"),
        },
    };
    let wrapped = DiagnosticError::from_diagnostic(diag_input);
    assert_eq!(wrapped.code(), "demo.poly");
    assert_eq!(wrapped.diagnostic().severity(), Severity::Note);
    assert_eq!(wrapped.as_ref().exit_code().get(), 4);
    assert_eq!(wrapped.sources().len(), 2);
    assert_eq!(wrapped.spans().len(), 2);
    assert_eq!(wrapped.notes().len(), 2);
    assert_eq!(wrapped.helps().len(), 2);
    assert_eq!(wrapped.causes().len(), 4);
    assert_eq!(wrapped.url(), Some("https://example.test/poly"));
    let owned = wrapped.into_diagnostic();
    assert_eq!(owned.code(), "demo.poly");

    let empty_url = Diagnostic::from(StringUrlDiagnostic {
        raw_url: String::new(),
        borrowed_url: "https://example.test/str",
        text_note: Text::plain("direct text"),
    });
    assert_eq!(empty_url.url(), Some("https://example.test/str"));
    let owned_url = Diagnostic::from(StringUrlDiagnostic {
        raw_url: "https://example.test/owned".to_owned(),
        borrowed_url: "",
        text_note: Text::plain("direct text"),
    });
    assert_eq!(owned_url.url(), Some("https://example.test/owned"));

    let empty_splice = text! { code { #("") "ok" } };
    assert_eq!(empty_splice.plain_text(), "ok");
}

#[rstest]
fn markdown_excerpt_omits_blank_only_source_and_at_match_keeps_struct_literal_parens() {
    let blank = Diagnostic::builder()
        .code("demo.blank")
        .title("blank source")
        .source(
            SourceText::builder()
                .name("empty.toml")
                .text(indoc! {"


                "})
                .build(),
        )
        .span(
            LabeledSpan::builder()
                .source("empty.toml")
                .range(0..1)
                .build(),
        )
        .build();
    assert_snapshot!(
        blank.to_markdown(),
        @"
        **error**[`demo.blank`]: blank source

        `empty.toml:1:1`

        - `empty.toml:1:1`
        "
    );

    let matched = text! {
        @match (Key { id: 1 }) {
            Key { id: 1 } => { strong("one") }
            Key { id: _ } => { muted("other") }
        }
    };
    assert_eq!(matched.to_markdown(), "**one**");

    let entry = KeyEntry::Active { id: 7 };
    let let_pat = text! {
        @if (let KeyEntry::Active { id } = entry) {
            code { #(id) }
        }
    };
    assert_eq!(let_pat.to_markdown(), "`7`");
}
