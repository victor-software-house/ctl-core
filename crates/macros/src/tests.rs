//! Unit tests covering macro expansions (formatted with `prettyplease` into
//! `insta` `.snap` files), macro-level static checks, and partial-input error
//! recovery with completion probes.

use indoc::indoc;
use insta::assert_snapshot;
use litrs::StringLit;
use prettyplease::unparse;
use proc_macro2::{Span, TokenStream, TokenTree};
use quote::quote;
use rstest::rstest;
use syn::{File, parse2};

use crate::{
    cursor::Diagnostics,
    diagnostic::expand as expand_diagnostic,
    parse_doc::expand_doc,
    parse_inline::expand_text,
    parse_skill::expand_skill,
    parse_topic::expand_topic,
    validate::{validate_non_empty, validate_unique_topic_names},
};

fn format_tokens(tokens: &TokenStream) -> String {
    let wrapped = quote!(fn __expanded() { #tokens });
    let file: File = parse2(wrapped).expect("macro emits syntactically valid Rust");
    unparse(&file)
}

#[test]
fn macro_level_validators_flag_blank_fields_and_duplicate_topics() {
    let span = Span::call_site();
    let mut diag = Diagnostics::default();

    assert!(validate_non_empty(span, "MIT", "skill license", &mut diag));
    assert!(!validate_non_empty(span, "   ", "skill license", &mut diag));
    validate_unique_topic_names(
        &[(span, "store".to_owned()), (span, "Store".to_owned())],
        &mut diag,
    );
    assert!(!diag.is_empty());
}

#[test]
fn text_macro_folds_adjacent_literals_and_emits_completion_probe_on_partial_input() {
    let expanded = expand_text(quote! {
        "Commit " "every " code("pm.lock") br;
    });
    assert_snapshot!("text_folds_literals_and_roles", format_tokens(&expanded));

    let partial = expand_text(quote! {
        "Run " co
    });
    assert_snapshot!("text_partial_input_probe", format_tokens(&partial));
}

#[test]
fn text_macro_decodes_escapes_and_raw_strings_through_litrs() {
    let raw_token = format!("r#{q}raw {q}text{q}{q}#", q = '"');
    let raw_stream: TokenStream = raw_token.parse().expect("valid raw string literal");
    let continuation = format!(r#""hello \{}    world""#, '\n');
    let cont_stream: TokenStream = continuation.parse().expect("valid continuation literal");

    let expanded = expand_text(quote! {
        "a\tb\r\n\'\"\\" "\0\x41\u{1F600}" #raw_stream #cont_stream
    });
    assert_snapshot!("text_decodes_string_escapes", format_tokens(&expanded));
}

#[test]
fn doc_macro_dedents_static_code_block_and_recovers_partial_blocks() {
    let indented = indoc! {"

            # doc.yaml
            dir: other/.changeset
    "};
    let expanded = expand_doc(quote! {
        code_block("yaml") {
            #indented
        }
        code_block(verbatim "yaml") {
            "    keep"
        }
        sec
    });
    assert_snapshot!(
        "doc_dedents_code_block_and_recovers_partial",
        format_tokens(&expanded)
    );
}

#[test]
fn skill_and_topic_macros_expand_cleanly_and_catch_duplicates() {
    let expanded = expand_skill(quote! {
        description: "Install, lock, and project asset packs.",
        license: "MIT",
        commands_slot;
        @if flag {
            p { "Enabled." }
        } else {
            p { "Disabled." }
        }
        topic("store") {
            summary: "Store inspection",
            aliases: ["gc"],
            p { "Verify trees." }
        }
        topic("gc") {
            summary: "Duplicate slug",
            p { "Conflict." }
        }
    });
    assert_snapshot!("skill_with_duplicate_topic_error", format_tokens(&expanded));

    let standalone = expand_topic(quote! {
        slug: "projections",
        summary: "Built-in presets",
        aliases: ["presets"],
        p { "Exports env vars." }
    });
    assert_snapshot!("topic_standalone", format_tokens(&standalone));
}

#[test]
fn skill_macro_expands_rich_examples_layout_and_align_tables() {
    let multiline = indoc! {r"

            lookup map https://docs.rs/clap --json \
              | jq -r '.urls[]'
    "};
    let block_src = indoc! {"

            lookup fetch https://docs.rs/clap
            lookup auth status --json
    "};
    let expanded = expand_skill(quote! {
        description: "Look up web documentation.",
        examples_layout: ::ctl_core::catalog::ExamplesLayout::Auto,
        align_tables;
        examples {
            { "Discover site URLs via " code("llms.txt") " and sitemap" } => "lookup map https://docs.rs/clap --json",
            { "Pipe mapped URLs through " code("jq") } => #multiline,
            "Explicit code block" => code_block("sh") { #block_src },
        }
    });
    assert_snapshot!(
        "skill_rich_examples_and_align_tables",
        format_tokens(&expanded)
    );
}

#[test]
fn skill_if_else_allows_same_topic_in_mutually_exclusive_branches() {
    let exclusive = expand_skill(quote! {
        description: "Manage tasks.",
        @if flag {
            topic("store") { summary: "Fast store", p { "Fast." } }
        } else {
            topic("store") { summary: "Full store", p { "Full." } }
        }
    });
    assert_eq!(exclusive.to_string().matches("compile_error !").count(), 0);

    let outer_conflict = expand_skill(quote! {
        description: "Manage tasks.",
        topic("store") { summary: "Top", p { "Top." } }
        @if flag {
            topic("alpha") { summary: "Alpha", p { "A." } }
        } else {
            topic("store") { summary: "Conflict", p { "B." } }
        }
    });
    assert_eq!(
        outer_conflict
            .to_string()
            .matches("compile_error !")
            .count(),
        1
    );

    let inner_conflict = expand_skill(quote! {
        description: "Manage tasks.",
        @if flag {
            topic("store") { summary: "One", p { "A." } }
            topic("store") { summary: "Two", p { "B." } }
        } else {
            topic("other") { summary: "Other", p { "C." } }
        }
    });
    assert_eq!(
        inner_conflict
            .to_string()
            .matches("compile_error !")
            .count(),
        1
    );
}

#[rstest]
#[case::text(
    expand_text(quote! {
        plain("a") plain { "b" }
        code() code("a", "b", "c") code
        link link("https://a.test") link("a", "b", "c")
        @if cond { "t" } else { "f" }
        @if cond "no-brace"
        @if cond { "t" } else "no-brace"
        @for x in xs { (x) }
        @for bad_header { "x" }
        @for (x in xs) "no-brace"
        @unknown { "x" }
        @ 123
    }),
    14,
)]
#[case::doc(
    expand_doc(quote! {
        h p section section("T") ul ol
        ul { li bad 123 @if c { li { "a" } } else { li { "b" } } @for (x in xs) { li { (x) } } }
        table table { bad } table { head } table(123) { head { "A" } }
        table(bogus) { head { code("A"), id("B"), numeric("C"), ellipsis("D"), bad("E") } }
        table {
            head { "A", "B" }
            row row { "only1" } bad 123
            @if c { row { "1", { "2" } } } else { row { "3", "4" } }
            @for (x in xs) { row { x, x } }
        }
        code_block verbatim
        fields fields { "k" => { "v" }, bad_entry }
        fields { @if c { "a" => "1", } else { "b" => "2", } @for ((k, v) in m) { k => v, } }
        notice notice() notice(bogus) { "x" } notice(error)
        rule 123
        @if c { p { "a" } } else { p { "b" } }
    }),
    30,
)]
#[case::skill(
    expand_skill(quote! {
        description "",
        name: "valid-name",
        license: "",
        compatibility: "Requires Unix",
        allowed_tools: ["a"],
        stub: StubConfig::new(),
        budget: SkillBudget::Unlimited,
        sentinel: SkillSentinel::Disabled,
        stub_intro: "hi",
        metadata { "k" => "v", bad }
        metadata
        references { "p" => "t", }
        examples { @if c { "a" => "b", } @for ((k, v) in xs) { k => v, } "" => "", bad }
        examples
        examples_slot; environment_slot; errors_slot; topics_slot; omit_commands;
        topic topics: dyn_topics, topics,
        @if flag {
            license: "MIT",
            metadata { "env" => "ci", }
            p { "cond" }
            examples { "s" => "c", }
            topic("dup") { summary: "One", p { "a" } }
        } else {
            p { "fallback" }
        }
        @if flag "missing",
        @for (x in xs) {
            topic("dup") { summary: "Two", p { (x) } }
        }
        @for (x in xs) "missing",
        @for bad { p { "x" } }
        @bogus { p { "x" } }
        @ 123
        unknown_directive
    }),
    20,
)]
#[case::topic(
    expand_topic(quote! {
        @if cond { p { "before frontmatter" } }
        (extra_doc)
        slug: "valid-slug",
        summary: "",
        aliases: ["a"],
        keywords: ["k"],
        slug: dyn_slug,
        unknown_kw
        123
    }),
    2,
)]
fn macro_parsers_recover_cleanly_from_malformed_and_control_edge_cases(
    #[case] expanded: TokenStream,
    #[case] expected_errors: usize,
) {
    assert_eq!(
        expanded.to_string().matches("compile_error !").count(),
        expected_errors
    );
}

fn collect_compile_errors(stream: &TokenStream, out: &mut Vec<String>) {
    let tokens: Vec<TokenTree> = stream.clone().into_iter().collect();
    for (idx, tt) in tokens.iter().enumerate() {
        if let TokenTree::Ident(ident) = tt
            && ident == "compile_error"
            && let Some(TokenTree::Punct(bang)) = tokens.get(idx + 1)
            && bang.as_char() == '!'
            && let Some(TokenTree::Group(args)) = tokens.get(idx + 2)
            && let Some(TokenTree::Literal(lit)) = args.stream().into_iter().next()
            && let Ok(parsed) = StringLit::parse(lit.to_string())
        {
            out.push(parsed.into_value());
        } else if let TokenTree::Group(group) = tt {
            collect_compile_errors(&group.stream(), out);
        }
    }
}

fn compile_errors(stream: &TokenStream) -> Vec<String> {
    let mut out = Vec::new();
    collect_compile_errors(stream, &mut out);
    out
}

#[rstest]
#[case::adjacent_literals(
    expand_doc(quote! {
        code_block("yaml") {
            "name: demo"
            "services:"
        }
    }),
    &[
        r##"`code_block` takes a single string literal or expression, not multiple string literals; use one multiline raw string literal (`r#"..."#`), which `code_block` auto-dedents at compile time"##,
    ],
)]
#[case::comma_separated_literals(
    expand_doc(quote! {
        code_block("yaml") { "name: demo", "services:" }
    }),
    &[
        r##"`code_block` takes a single string literal or expression, not multiple string literals; use one multiline raw string literal (`r#"..."#`), which `code_block` auto-dedents at compile time"##,
    ],
)]
#[case::empty_code_block(
    expand_doc(quote! {
        code_block("yaml") {}
    }),
    &[
        r##"empty `code_block`: expected a single multiline string literal (`r#"..."#`) or string expression"##,
    ],
)]
#[case::verbatim_empty_and_adjacent(
    expand_doc(quote! {
        verbatim {}
        verbatim { "a" "b" }
    }),
    &[
        r##"empty `verbatim`: expected a single string literal (`r#"..."#`) or string expression"##,
        r##"`verbatim` takes a single string literal or expression, not multiple string literals; use one multiline raw string literal (`r#"..."#`)"##,
    ],
)]
#[case::skill_example_code_block(
    expand_skill(quote! {
        description: "Manage boxes.",
        examples {
            "Multi" => code_block("sh") { "a" "b" },
            "Empty" => code_block("sh") {},
        }
    }),
    &[
        r##"`code_block` takes a single string literal or expression, not multiple string literals; use one multiline raw string literal (`r#"..."#`), which `code_block` auto-dedents at compile time"##,
        r##"empty `code_block`: expected a single multiline string literal (`r#"..."#`) or string expression"##,
    ],
)]
#[case::method_call_expression(
    expand_doc(quote! {
        code_block("sh") { "echo hi\n".trim() }
    }),
    &[],
)]
fn code_block_and_verbatim_diagnostics_recover_into_valid_rust(
    #[case] expanded: TokenStream,
    #[case] expected: &[&str],
) {
    let _formatted = format_tokens(&expanded);
    assert_eq!(
        compile_errors(&expanded),
        expected,
        "macro should emit exact compile_error diagnostics for malformed code_block/verbatim bodies"
    );
}

#[rstest]
fn text_and_doc_macros_expand_at_match_and_display_splice() {
    let text_expanded = expand_text(quote! {
        code { #(path) ":" #(line) ":" #(col) }
        @match mode {
            Mode::Error => { error("error") }
            Mode::Warning => { warning("warning") }
        }
    });
    assert_snapshot!(
        "text_at_match_and_display_splice",
        format_tokens(&text_expanded)
    );

    let doc_expanded = expand_doc(quote! {
        @match state {
            State::Empty => { p { muted("none") } }
            State::Items(items) => {
                ul {
                    @for item in items {
                        li { code { #(item.path) ":" #(item.line) } }
                    }
                }
            }
        }
    });
    assert_snapshot!(
        "doc_at_match_and_display_splice",
        format_tokens(&doc_expanded)
    );

    let struct_scrutinee = expand_text(quote! {
        @match (Key { id: 1 }) {
            Key { id: 1 } => { "one" }
            Key { id: _ } => { "other" }
        }
    });
    assert_eq!(compile_errors(&struct_scrutinee), Vec::<String>::new());
    let _parsed: File = parse2(quote! { fn __f() { #struct_scrutinee } })
        .expect("parenthesized struct literal scrutinee emits valid Rust");

    let missing_body = expand_text(quote! { @match x "missing-body" });
    assert_eq!(
        compile_errors(&missing_body),
        vec!["expected `{ pat => { ... }, ... }` body after `@match`"]
    );
    let missing_arrow = expand_text(quote! { @match x { bad_arm } });
    assert_eq!(
        compile_errors(&missing_arrow),
        vec!["expected `pattern => { ... }` arm in `@match`"]
    );
    let missing_arm_brace = expand_text(quote! { @match x { a => "missing-brace" } });
    assert_eq!(
        compile_errors(&missing_arm_brace),
        vec!["expected `{ ... }` arm body after `=>` in `@match`"]
    );
}

#[rstest]
fn derive_diagnostic_expands_struct_and_enum_cleanly() {
    let struct_expanded = expand_diagnostic(quote! {
        #[diagnostic(
            code = "demo.port",
            severity = error,
            exit_code = 2,
            url = "https://example.test/docs/port",
            title { "bad port " code { #(host) ":" #(port) } },
            help { "use a non-zero port" },
        )]
        struct BadPort<'a> {
            host: &'a str,
            port: u16,
            #[diagnostic(source_text)]
            source: SourceText,
            #[diagnostic(primary_span, label { "port " code { #(port) } })]
            span: LabeledSpan,
        }
    });
    let file: File = parse2(struct_expanded).expect("struct derive emits valid Rust");
    assert_snapshot!("derive_diagnostic_struct", unparse(&file));

    let enum_expanded = expand_diagnostic(quote! {
        enum ConfigError {
            #[diagnostic(code = "demo.missing", severity = warning)]
            Missing { key: String },
            #[diagnostic(transparent)]
            Other(DiagnosticError),
        }
    });
    let enum_file: File = parse2(enum_expanded).expect("enum derive emits valid Rust");
    assert_snapshot!("derive_diagnostic_enum", unparse(&enum_file));
}

#[rstest]
#[case::unit_struct(quote! {
    #[diagnostic(code = "demo.unit", severity = note, title { "unit" })]
    struct UnitDiag;
})]
#[case::tuple_struct_all_dynamic(quote! {
    #[diagnostic(
        code(dynamic_code()),
        severity(dynamic_severity()),
        exit_code(dynamic_exit()),
        url(dynamic_url()),
        note { "note " #(f0) },
        cause { "cause " #(f0) },
    )]
    struct TupleDiag(
        String,
        #[diagnostic(span)] LabeledSpan,
        #[diagnostic(secondary_span)] LabeledSpan,
        #[diagnostic(note)] String,
        #[diagnostic(help)] String,
        #[diagnostic(cause)] String,
        #[diagnostic(error_source)] IoError,
        #[diagnostic(url)] String,
        #[diagnostic(code)] String,
        #[diagnostic(severity)] Severity,
        #[diagnostic(exit_code)] NonZeroU8,
    );
})]
#[case::transparent_struct_named(quote! {
    #[diagnostic(transparent)]
    struct NamedWrap { inner: DiagnosticError }
})]
#[case::transparent_struct_tuple(quote! {
    #[diagnostic(transparent)]
    struct TupleWrap(DiagnosticError);
})]
#[case::enum_unit_and_named_transparent(quote! {
    enum RichEnum {
        #[diagnostic(code = "demo.help", severity = help, title { "help" })]
        UnitHelp,
        #[diagnostic(transparent)]
        Named { inner: DiagnosticError },
    }
})]
fn derive_diagnostic_expands_all_shapes_and_roles(#[case] input: TokenStream) {
    let expanded = expand_diagnostic(input);
    assert_eq!(compile_errors(&expanded), Vec::<String>::new());
    let _parsed: File = parse2(expanded).expect("derive emits valid Rust");
}

#[rstest]
#[case::missing_code(
    quote! { struct MissingCode { value: u32 } },
    r#"missing `#[diagnostic(code = "...")]` or `#[diagnostic(code)]` field"#
)]
#[case::bad_transparent_arity(
    quote! { #[diagnostic(transparent)] struct TwoFields(u32, u32); },
    "`#[diagnostic(transparent)]` requires a struct or variant with exactly one field"
)]
#[case::transparent_with_extra_attr(
    quote! { #[diagnostic(transparent, code = "demo.x")] struct Conflict(DiagnosticError); },
    "`#[diagnostic(transparent)]` cannot be combined with other `#[diagnostic(...)]` attributes"
)]
#[case::label_without_span(
    quote! {
        #[diagnostic(code = "demo.x")]
        struct BadLabel {
            #[diagnostic(label { "oops" })]
            x: u32,
        }
    },
    "`label { ... }` must accompany `span`, `primary_span`, or `secondary_span`"
)]
#[case::label_on_non_span(
    quote! {
        #[diagnostic(code = "demo.x")]
        struct BadLabelRole {
            #[diagnostic(note, label { "oops" })]
            x: String,
        }
    },
    "`label { ... }` is only valid on `span`, `primary_span`, or `secondary_span` fields (not `note`)"
)]
#[case::union_unsupported(
    quote! { union BadUnion { a: u32 } },
    "`#[derive(Diagnostic)]` does not support unions"
)]
#[case::enum_container_attr_rejected(
    quote! { #[diagnostic(code = "demo.x")] enum BadEnum { A } },
    "`#[diagnostic(...)]` attributes belong on each enum variant, not the enum itself"
)]
#[case::unknown_container_clause(
    quote! { #[diagnostic(bogus = 1)] struct BadClause; },
    "unknown `#[diagnostic(bogus)]` clause; expected `code`, `severity`, `exit_code`, `url`, `title`, `note`, `help`, `cause`, or `transparent`"
)]
#[case::unknown_severity(
    quote! { #[diagnostic(code = "demo.x", severity = fatal)] struct BadSev; },
    "unknown severity `fatal`; expected `error`, `warning`, `note`, or `help` (or use `severity(expr)`)"
)]
#[case::duplicate_code(
    quote! { #[diagnostic(code = "a", code = "b")] struct DupCode; },
    "duplicate `#[diagnostic(code)]` attribute"
)]
#[case::unknown_field_attr(
    quote! {
        #[diagnostic(code = "demo.x")]
        struct BadField {
            #[diagnostic(mystery)]
            x: u32,
        }
    },
    "unknown field attribute `#[diagnostic(mystery)]`"
)]
fn derive_diagnostic_rejects_invalid_attributes(
    #[case] input: TokenStream,
    #[case] expected: &str,
) {
    let expanded = expand_diagnostic(input);
    assert_eq!(compile_errors(&expanded), vec![expected]);
}
