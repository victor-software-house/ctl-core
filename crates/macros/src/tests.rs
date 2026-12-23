//! Unit tests covering macro expansions (formatted with `prettyplease` into
//! `insta` `.snap` files), macro-level static checks, and partial-input error
//! recovery with completion probes.

use indoc::indoc;
use insta::assert_snapshot;
use prettyplease::unparse;
use proc_macro2::{Span, TokenStream};
use quote::quote;
use rstest::rstest;
use syn::{File, parse2};

use crate::cursor::Diagnostics;
use crate::parse_doc::expand_doc;
use crate::parse_inline::expand_text;
use crate::parse_skill::expand_skill;
use crate::parse_topic::expand_topic;
use crate::validate::{validate_non_empty, validate_unique_topic_names};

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
