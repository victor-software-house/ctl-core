//! Unit tests covering string decoding, compile-time dedent, static validation,
//! and partial-input error recovery with completion probes.

use indoc::indoc;
use insta::assert_snapshot;
use proc_macro2::Span;
use quote::quote;
use rstest::rstest;

use crate::cursor::Diagnostics;
use crate::dedent::dedent_source;
use crate::parse_doc::expand_doc;
use crate::parse_inline::expand_text;
use crate::parse_skill::expand_skill;
use crate::parse_topic::expand_topic;
use crate::validate::{
    validate_compatibility, validate_description, validate_slug, validate_unique_topic_names,
    validate_url,
};

#[test]
fn dedent_strips_common_indent_and_blank_bookends() {
    let raw = indoc! {r#"

            [projections]
              default = "nu"

            [store]
    "#};
    let expected = indoc! {r#"
        [projections]
          default = "nu"

        [store]"#};
    assert_eq!(dedent_source(raw), expected);
    assert_eq!(dedent_source("single line"), "single line");
}

#[rstest]
#[case::valid_slug("pm-cli", true)]
#[case::uppercase_rejected("PM", false)]
#[case::double_hyphen_rejected("a--b", false)]
#[case::leading_hyphen_rejected("-pm", false)]
#[case::empty_rejected("", false)]
fn slug_validator_enforces_agentskills_rules(#[case] input: &str, #[case] expected: bool) {
    let mut diag = Diagnostics::default();
    assert_eq!(
        validate_slug(Span::call_site(), input, "name", &mut diag),
        expected
    );
    assert_eq!(diag.is_empty(), expected);
}

#[rstest]
#[case::valid_https("https://agentskills.io/spec", true)]
#[case::valid_http("http://localhost:8080", true)]
#[case::valid_file("file:///tmp/demo", true)]
#[case::javascript_rejected("javascript:alert(1)", false)]
#[case::crlf_rejected("https://example.com\r\nfoo", false)]
fn url_validator_accepts_safe_schemes_only(#[case] url: &str, #[case] expected: bool) {
    let mut diag = Diagnostics::default();
    assert_eq!(validate_url(Span::call_site(), url, &mut diag), expected);
    assert_eq!(diag.is_empty(), expected);
}

#[test]
fn description_compatibility_and_duplicate_topic_validators_catch_errors() {
    let span = Span::call_site();
    let mut diag = Diagnostics::default();
    assert!(validate_description(span, "Valid description.", &mut diag));
    assert!(!validate_description(span, "  padded  ", &mut diag));
    assert!(validate_compatibility(span, "Requires pm.", &mut diag));
    assert!(!validate_compatibility(span, "", &mut diag));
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
    assert_snapshot!(
        expanded.to_string(),
        @r#"{ let mut __ctl_text = :: ctl_core :: document :: Text :: new () ; __ctl_text = __ctl_text . text ("Commit every ") ; let _ : fn () = || { let _ = :: ctl_core :: __dsl :: inline :: code ; } ; __ctl_text = __ctl_text . append_spans (:: ctl_core :: document :: Role :: Code , "pm.lock") ; let _ : fn () = || { let _ = :: ctl_core :: __dsl :: inline :: br ; } ; __ctl_text = __ctl_text . hard_break () ; __ctl_text }"#
    );

    let partial = expand_text(quote! {
        "Run " co
    });
    assert_snapshot!(
        partial.to_string(),
        @r#"{ let mut __ctl_text = :: ctl_core :: document :: Text :: new () ; __ctl_text = __ctl_text . text ("Run ") ; let _ : fn () = || { use :: ctl_core :: __dsl :: inline :: * ; let _ = co ; } ; __ctl_text }"#
    );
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
        expanded.to_string(),
        @r##"{ let mut __ctl_doc = :: ctl_core :: document :: Document :: new () ; let _ : fn (:: ctl_core :: __dsl :: completions :: DocBlocks) = | __v | { if let :: ctl_core :: __dsl :: completions :: DocBlocks :: code_block { } = __v { } } ; __ctl_doc = __ctl_doc . code (:: ctl_core :: document :: CodeBlock :: new ("yaml" , "# doc.yaml\ndir: other/.changeset")) ; let _ : fn (:: ctl_core :: __dsl :: completions :: DocBlocks) = | __v | { if let :: ctl_core :: __dsl :: completions :: DocBlocks :: code_block { } = __v { } } ; __ctl_doc = __ctl_doc . code (:: ctl_core :: document :: CodeBlock :: new ("yaml" , "    keep")) ; let _ : fn () = || { use :: ctl_core :: __dsl :: completions :: DocBlocks :: * ; let _ = sec ; } ; __ctl_doc }"##
    );
}

#[test]
fn skill_and_topic_macros_expand_cleanly_and_catch_duplicates() {
    let expanded = expand_skill(quote! {
        description: "Install, lock, and project asset packs.",
        license: "MIT",
        commands_slot;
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
    assert_snapshot!(
        expanded.to_string(),
        @r#"{ :: core :: compile_error ! ("duplicate topic slug or alias `gc` (conflicts with `gc`)") ; let _ : fn () = || { let _ = :: ctl_core :: __dsl :: completions :: SkillDirectives :: commands_slot ; } ; let mut __ctl_parts : :: std :: vec :: Vec < :: ctl_core :: catalog :: skill :: SkillPart > = :: std :: vec :: Vec :: new () ; __ctl_parts . push (:: ctl_core :: catalog :: skill :: SkillPart :: Commands) ; let mut __ctl_examples : :: std :: vec :: Vec < :: ctl_core :: catalog :: CommandExample > = :: std :: vec :: Vec :: new () ; let mut __ctl_topics : :: std :: vec :: Vec < :: ctl_core :: catalog :: skill :: SkillTopic > = :: std :: vec :: Vec :: new () ; __ctl_topics . push ({ let mut __ctl_topic_doc = :: ctl_core :: document :: Document :: new () ; let _ : fn (:: ctl_core :: __dsl :: completions :: DocBlocks) = | __v | { if let :: ctl_core :: __dsl :: completions :: DocBlocks :: p { } = __v { } } ; __ctl_topic_doc = __ctl_topic_doc . paragraph ({ let mut __ctl_text = :: ctl_core :: document :: Text :: new () ; __ctl_text = __ctl_text . text ("Verify trees.") ; __ctl_text }) ; :: ctl_core :: catalog :: skill :: SkillTopic :: builder () . slug (const { :: ctl_core :: catalog :: skill :: TopicSlug :: from_static ("store") }) . summary ("Store inspection") . aliases (["gc"]) . body (__ctl_topic_doc) . build () }) ; __ctl_topics . push ({ let mut __ctl_topic_doc = :: ctl_core :: document :: Document :: new () ; let _ : fn (:: ctl_core :: __dsl :: completions :: DocBlocks) = | __v | { if let :: ctl_core :: __dsl :: completions :: DocBlocks :: p { } = __v { } } ; __ctl_topic_doc = __ctl_topic_doc . paragraph ({ let mut __ctl_text = :: ctl_core :: document :: Text :: new () ; __ctl_text = __ctl_text . text ("Conflict.") ; __ctl_text }) ; :: ctl_core :: catalog :: skill :: SkillTopic :: builder () . slug (const { :: ctl_core :: catalog :: skill :: TopicSlug :: from_static ("gc") }) . summary ("Duplicate slug") . body (__ctl_topic_doc) . build () }) ; let mut __ctl_meta : :: std :: collections :: BTreeMap < :: std :: string :: String , :: std :: string :: String > = :: std :: collections :: BTreeMap :: new () ; :: ctl_core :: catalog :: skill :: SkillDoc :: builder () . description (const { :: ctl_core :: catalog :: skill :: SkillDescription :: from_static ("Install, lock, and project asset packs.") }) . license ("MIT") . metadata (__ctl_meta) . parts (__ctl_parts) . examples (__ctl_examples) . topics (__ctl_topics) . build () }"#
    );

    let standalone = expand_topic(quote! {
        slug: "projections",
        summary: "Built-in presets",
        aliases: ["presets"],
        p { "Exports env vars." }
    });
    assert_snapshot!(
        standalone.to_string(),
        @r#"{ { let mut __ctl_topic_doc = :: ctl_core :: document :: Document :: new () ; let _ : fn (:: ctl_core :: __dsl :: completions :: DocBlocks) = | __v | { if let :: ctl_core :: __dsl :: completions :: DocBlocks :: p { } = __v { } } ; __ctl_topic_doc = __ctl_topic_doc . paragraph ({ let mut __ctl_text = :: ctl_core :: document :: Text :: new () ; __ctl_text = __ctl_text . text ("Exports env vars.") ; __ctl_text }) ; :: ctl_core :: catalog :: skill :: SkillTopic :: builder () . slug (const { :: ctl_core :: catalog :: skill :: TopicSlug :: from_static ("projections") }) . summary ("Built-in presets") . aliases (["presets"]) . body (__ctl_topic_doc) . build () } }"#
    );
}

#[test]
fn string_literal_decoder_handles_escapes_raw_strings_and_non_strings() {
    use proc_macro2::Literal;

    use crate::dedent::decode_string_literal;

    let decoded = |raw: &str| {
        let stream: proc_macro2::TokenStream = raw.parse().expect("valid token");
        let Some(proc_macro2::TokenTree::Literal(lit)) = stream.into_iter().next() else {
            panic!("expected literal for {raw}");
        };
        decode_string_literal(&lit)
    };

    assert_eq!(decoded(r#""plain""#).as_deref(), Some("plain"));
    let raw_token = format!("r#{q}raw {q}text{q}{q}#", q = '"');
    assert_eq!(decoded(&raw_token).as_deref(), Some(r#"raw "text""#));
    assert_eq!(
        decoded(r#""a\tb\r\n\'\"\\""#).as_deref(),
        Some("a\tb\r\n'\"\\")
    );
    assert_eq!(
        decoded(r#""\0\x41\u{1F600}""#).as_deref(),
        Some("\0A\u{1F600}")
    );
    let continuation = format!(r#""hello \{}    world""#, '\n');
    assert_eq!(decoded(&continuation).as_deref(), Some("hello world"));
    assert_eq!(decode_string_literal(&Literal::u32_suffixed(7)), None);
}

#[test]
fn validators_report_length_character_and_boundary_errors() {
    let span = Span::call_site();
    let mut diag = Diagnostics::default();

    let long_slug = "a".repeat(65);
    assert!(!validate_slug(span, &long_slug, "name", &mut diag));
    assert!(!validate_slug(span, "bad-", "name", &mut diag));
    assert!(!validate_slug(span, "bad_slug", "name", &mut diag));

    let long_desc = "d".repeat(1025);
    assert!(!validate_description(span, "", &mut diag));
    assert!(!validate_description(span, &long_desc, &mut diag));

    let long_compat = "c".repeat(501);
    assert!(!validate_compatibility(span, "   ", &mut diag));
    assert!(!validate_compatibility(span, &long_compat, &mut diag));

    let long_url = format!("https://example.com/{}", "x".repeat(2080));
    assert!(!validate_url(span, &long_url, &mut diag));
    assert!(!validate_url(
        span,
        "https://example.com/has space",
        &mut diag
    ));
    assert!(!diag.is_empty());
}

#[test]
fn macro_parsers_recover_cleanly_from_malformed_and_control_edge_cases() {
    let cases = [
        expand_text(quote! {
            plain("a") plain { "b" }
            code() code("a", "b", "c") code
            link link("https://a.test") link("a", "b", "c")
            link("javascript:alert(1)", "bad")
            @if cond { "t" } else { "f" }
            @if cond "no-brace"
            @if cond { "t" } else "no-brace"
            @for x in xs { (x) }
            @for bad_header { "x" }
            @for (x in xs) "no-brace"
            @unknown { "x" }
            @ 123
        }),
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
        expand_skill(quote! {
            description "",
            name: "BAD",
            license: "",
            compatibility: "",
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
        expand_topic(quote! {
            @if cond { p { "before frontmatter" } }
            (extra_doc)
            slug: "valid-slug",
            summary: "",
            aliases: ["a"],
            keywords: ["k"],
            slug: "BAD",
            slug: dyn_slug,
            unknown_kw
            123
        }),
    ];

    let errors: Vec<usize> = cases
        .iter()
        .map(|ts| ts.to_string().matches("compile_error !").count())
        .collect();
    assert_eq!(errors, vec![15, 30, 23, 3]);
}
