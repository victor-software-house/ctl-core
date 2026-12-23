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
