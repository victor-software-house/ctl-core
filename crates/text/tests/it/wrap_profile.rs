//! Integration tests for allocation-free `WrapProfile` metrics and fold
//! break counting.

use ctl_text::{Context, Overflow, Text};
use indoc::indoc;
use rstest::rstest;

#[rstest]
#[case::pipe_choices("[json|terminal|markdown|github|ai|sarif]")]
#[case::indented_pipe_choices("  [json|terminal|markdown]")]
#[case::prose(
    "Pretty-output colour policy. JSON never contains ANSI [default: auto] [env: APP_COLOR]"
)]
#[case::indented_multiline(indoc! {"
      indented first line
    second\tline with 日本語 and 👨‍👩‍👧‍👦"})]
#[case::empty("")]
fn wrap_profile_matches_render_as_and_next_width_invariance(
    #[case] input: &str,
    #[values(Overflow::KeepWords, Overflow::Fold, Overflow::Ellipsis)] overflow: Overflow,
) {
    let text = Text::plain(input);
    let base = Context::new(80);
    let profile = text.wrap_profile(&base, overflow);
    let evaluated: Vec<(u32, u32)> = (0_u16..=80)
        .map(|width| {
            let expected =
                u32::try_from(text.render_as(&base.at_width(width), overflow).len()).unwrap();
            let (metrics, folds) = profile.metrics_with_folds(width);
            assert_eq!(profile.metrics(width), metrics);
            assert_eq!(
                metrics.lines, expected,
                "height mismatch at width {width} for {overflow:?} on {input:?}"
            );
            if overflow != Overflow::Fold {
                assert_eq!(folds, 0, "non-folding policy must report zero folds");
            }
            (metrics.lines, folds)
        })
        .collect();

    for width in 1_u16..=80 {
        let (metrics, folds) = profile.metrics_with_folds(width);
        let limit = metrics
            .next_width
            .map_or(80, |next| next.saturating_sub(1).min(80));
        for probe in width..=limit {
            assert_eq!(
                evaluated[usize::from(probe)],
                (metrics.lines, folds),
                "metrics changed inside [{width}, {limit}] at {probe} (next_width={:?}) for {overflow:?}",
                metrics.next_width
            );
        }
    }
}

#[rstest]
#[case::multi_segment_folded(
    "aaaaaaaaaaaaaaaaaaaa bbbbbbbbbbbbbbbbbbbb cccccccccccccccccccc",
    19,
    6,
    3
)]
#[case::multi_segment_unfolded(
    "aaaaaaaaaaaaaaaaaaaa bbbbbbbbbbbbbbbbbbbb cccccccccccccccccccc",
    20,
    3,
    0
)]
#[case::cjk_width_one("あああああ", 1, 5, 4)]
#[case::cjk_width_three("あああああ", 3, 5, 4)]
#[case::cjk_width_four("あああああ", 4, 3, 2)]
#[case::cjk_width_five("あああああ", 5, 3, 2)]
#[case::cjk_width_six("あああああ", 6, 2, 1)]
#[case::cjk_width_ten("あああああ", 10, 1, 0)]
#[case::pipe_choices_legal_break("[json|terminal]", 9, 2, 0)]
#[case::pipe_choices_forced_fold("[json|terminal]", 8, 3, 1)]
fn wrap_profile_metrics_with_folds_counts_exact_cluster_breaks(
    #[case] input: &str,
    #[case] width: u16,
    #[case] expected_lines: u32,
    #[case] expected_folds: u32,
) {
    let profile = Text::plain(input).wrap_profile(&Context::new(80), Overflow::Fold);
    let (metrics, folds) = profile.metrics_with_folds(width);
    assert_eq!(
        (metrics.lines, folds),
        (expected_lines, expected_folds),
        "input={input:?} width={width}"
    );
}
