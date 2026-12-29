use std::num::NonZeroU16;

use ctl_text::{Context, Overflow, Text};
use rstest::rstest;

use super::{
    Extent, Framing, WidthBalance, column_floor, compact_folding_limits,
    curve::{ColumnCurve, HeaderPresence, eval_cell_metrics},
    solve,
};
use crate::{Column, Frame, Table};

fn nz(value: u16) -> NonZeroU16 {
    NonZeroU16::new(value).expect("non-zero test value")
}

fn extent(natural: u16, minimum: u16) -> Extent {
    Extent {
        natural,
        minimum,
        floor: 1,
        column_floor: 0,
        share: NonZeroU16::MIN,
    }
}

fn floored(natural: u16, minimum: u16, column_floor: u16) -> Extent {
    Extent {
        column_floor,
        ..extent(natural, minimum)
    }
}

fn shared(natural: u16, minimum: u16, column_floor: u16, share: u16) -> Extent {
    Extent {
        share: nz(share),
        ..floored(natural, minimum, column_floor)
    }
}

#[test]
fn natural_widths_that_fit_are_kept() {
    let extents = [extent(8, 8), extent(30, 4)];
    assert_eq!(
        solve(&extents, 38, Framing::Unframed, WidthBalance::WidestFirst),
        [8, 30]
    );
    assert_eq!(
        solve(&extents, 80, Framing::Unframed, WidthBalance::WidestFirst),
        [8, 30]
    );
}

#[test]
fn the_widest_column_gives_way_first() {
    let extents = [extent(8, 8), extent(70, 4)];
    assert_eq!(
        solve(&extents, 33, Framing::Unframed, WidthBalance::WidestFirst),
        [8, 25]
    );
}

#[test]
fn wide_columns_come_down_toward_the_next_widest() {
    let extents = [extent(20, 1), extent(30, 1), extent(40, 1)];
    assert_eq!(
        solve(&extents, 60, Framing::Unframed, WidthBalance::WidestFirst),
        [20, 20, 20]
    );
    assert_eq!(
        solve(&extents, 61, Framing::Unframed, WidthBalance::WidestFirst),
        [20, 21, 20]
    );
}

#[test]
fn a_column_never_goes_below_its_minimum() {
    let extents = [extent(30, 30), extent(40, 1)];
    assert_eq!(
        solve(&extents, 33, Framing::Unframed, WidthBalance::WidestFirst),
        [30, 3]
    );
}

#[test]
fn an_unframed_table_runs_past_the_width_when_minimums_do_not_fit() {
    let extents = [extent(30, 30), extent(40, 12)];
    assert_eq!(
        solve(&extents, 33, Framing::Unframed, WidthBalance::WidestFirst),
        [30, 12]
    );
}

#[test]
fn a_framed_table_goes_on_to_the_floors() {
    let extents = [extent(30, 30), extent(40, 12)];
    assert_eq!(
        solve(&extents, 33, Framing::Framed, WidthBalance::WidestFirst),
        [21, 12]
    );
}

#[test]
fn a_framed_table_folds_the_column_that_folds_anyway_and_keeps_the_other_word() {
    let extents = [
        Extent {
            natural: 8,
            minimum: 8,
            floor: 1,
            column_floor: 0,
            share: NonZeroU16::MIN,
        },
        Extent {
            natural: 60,
            minimum: 60,
            floor: 1,
            column_floor: 0,
            share: NonZeroU16::MIN,
        },
    ];
    assert_eq!(
        solve(&extents, 13, Framing::Framed, WidthBalance::WidestFirst),
        [8, 5]
    );
}

#[test]
fn columns_that_cannot_fit_alone_fold_together_widest_first() {
    let extents = [extent(30, 30), extent(40, 12), extent(10, 10)];
    assert_eq!(
        solve(&extents, 20, Framing::Framed, WidthBalance::WidestFirst),
        [7, 7, 6]
    );
}

#[test]
fn the_widest_widths_come_down_in_one_step() {
    let extents = [extent(u16::MAX, 1), extent(u16::MAX, 1)];
    assert_eq!(
        solve(&extents, 2, Framing::Unframed, WidthBalance::WidestFirst),
        [1, 1]
    );
}

#[test]
fn nothing_fits_below_the_floors() {
    let extents = [extent(30, 30), extent(40, 12)];
    assert_eq!(
        solve(&extents, 1, Framing::Framed, WidthBalance::WidestFirst),
        [1, 1]
    );
}

#[test]
fn the_column_floor_is_the_header_or_the_setting_and_never_past_the_natural_width() {
    assert_eq!(
        column_floor(30, 12, 8),
        12,
        "a header wider than the setting"
    );
    assert_eq!(
        column_floor(30, 4, 8),
        8,
        "a header narrower than the setting"
    );
    assert_eq!(
        column_floor(3, 3, 8),
        3,
        "a natural width below the setting"
    );
    assert_eq!(column_floor(30, 0, 8), 8, "no header");
    assert_eq!(column_floor(30, 12, 0), 0, "the setting off");
    assert_eq!(column_floor(30, 4, 12), 12, "a larger setting");
}

#[test]
fn the_shrink_pass_stops_at_the_column_floor() {
    let extents = [floored(30, 3, 8), floored(40, 1, 8)];
    assert_eq!(
        solve(&extents, 10, Framing::Unframed, WidthBalance::WidestFirst),
        [8, 8]
    );
    assert_eq!(
        solve(&extents, 20, Framing::Unframed, WidthBalance::WidestFirst),
        [10, 10]
    );
}

#[test]
fn a_column_floor_below_the_minimum_changes_nothing() {
    let extents = [floored(30, 30, 8), floored(40, 1, 8)];
    assert_eq!(
        solve(&extents, 33, Framing::Unframed, WidthBalance::WidestFirst),
        [30, 8]
    );
}

#[test]
fn the_fold_pass_stops_at_the_column_floor() {
    let extents = [floored(30, 30, 8), floored(40, 12, 8)];
    assert_eq!(
        solve(&extents, 5, Framing::Framed, WidthBalance::WidestFirst),
        [8, 8]
    );
    assert_eq!(
        solve(&extents, 33, Framing::Framed, WidthBalance::WidestFirst),
        [21, 12]
    );
}

#[test]
fn an_ellipsis_column_stops_at_its_column_floor() {
    let extents = [floored(30, 1, 8)];
    assert_eq!(
        solve(&extents, 3, Framing::Unframed, WidthBalance::WidestFirst),
        [8]
    );
    assert_eq!(
        solve(&extents, 3, Framing::Framed, WidthBalance::WidestFirst),
        [8]
    );
    assert_eq!(
        solve(
            &[extent(30, 1)],
            3,
            Framing::Unframed,
            WidthBalance::WidestFirst
        ),
        [3]
    );
}

#[test]
fn a_column_floor_of_zero_leaves_the_limits_as_they_are() {
    let extents = [floored(30, 30, 0), floored(40, 1, 0)];
    assert_eq!(
        solve(&extents, 33, Framing::Unframed, WidthBalance::WidestFirst),
        [30, 3]
    );
    assert_eq!(extents[1].limit(Framing::Unframed), 1);
    assert_eq!(extents[1].limit(Framing::Framed), 1);
}

#[test]
fn weighted_widest_first_respects_column_shares_and_bounds() {
    let extents = [
        shared(10, 1, 8, 1),
        shared(40, 1, 8, 1),
        shared(60, 1, 8, 3),
    ];
    assert_eq!(
        solve(&extents, 70, Framing::Unframed, WidthBalance::WidestFirst),
        [10, 15, 45]
    );
}

#[test]
fn weighted_widest_first_handles_two_sided_clamping_without_starving_middle_column() {
    let extents = [
        shared(10, 1, 1, 1),
        shared(80, 55, 1, 1),
        shared(100, 1, 1, 1),
    ];
    assert_eq!(
        solve(&extents, 150, Framing::Unframed, WidthBalance::WidestFirst),
        [10, 70, 70]
    );
    let weighted = [
        shared(10, 1, 1, 2),
        shared(80, 55, 1, 2),
        shared(100, 1, 1, 2),
    ];
    assert_eq!(
        solve(&weighted, 150, Framing::Unframed, WidthBalance::WidestFirst),
        [10, 70, 70]
    );
}

#[test]
fn weighted_widest_first_stops_at_limits_when_budget_is_below_limits() {
    let extents = [shared(30, 10, 8, 1), shared(40, 15, 8, 3)];
    assert_eq!(
        solve(&extents, 20, Framing::Unframed, WidthBalance::WidestFirst),
        [10, 15]
    );
}

#[test]
fn proportional_balance_shares_slack_by_flexible_width() {
    let extents = [floored(10, 1, 8), floored(40, 1, 8), floored(60, 1, 8)];
    assert_eq!(
        solve(&extents, 70, Framing::Unframed, WidthBalance::Proportional),
        [9, 25, 36]
    );
}

#[test]
fn proportional_balance_weights_flexible_width_by_share_and_caps_at_natural() {
    let extents = [shared(20, 1, 8, 10), shared(60, 1, 8, 1)];
    assert_eq!(
        solve(&extents, 40, Framing::Unframed, WidthBalance::Proportional),
        [20, 20]
    );
    assert_eq!(
        solve(&extents, 10, Framing::Unframed, WidthBalance::Proportional),
        [8, 8]
    );
}

/// An unframed table needs 8 for the id, 10 for the word "atomically",
/// and a gap of 2. A grid needs two fold limits of 8 and a frame of 7. With
/// the floor off, a grid column's limit is its widest cluster, 1.
#[test]
fn a_table_fits_when_its_limits_and_frame_fit_the_width() {
    let table = |frame| {
        Table::new([Column::new("id"), Column::new("title")])
            .frame(frame)
            .row(["QCTL-014", "Write a ledger atomically"])
    };
    assert!(table(Frame::Plain).fits(&Context::new(20)));
    assert!(!table(Frame::Plain).fits(&Context::new(19)));
    assert!(table(Frame::Grid).fits(&Context::new(23)));
    assert!(!table(Frame::Grid).fits(&Context::new(22)));
    assert!(table(Frame::Grid).column_floor(0).fits(&Context::new(9)));
    assert!(!table(Frame::Grid).column_floor(0).fits(&Context::new(8)));
}

#[test]
fn a_blank_table_fits_any_width() {
    let table = Table::new([Column::untitled(), Column::untitled()]);
    assert!(table.fits(&Context::new(0)));
}

#[test]
fn compact_folding_limits_relaxes_only_widest_overflowing_columns() {
    assert_eq!(
        compact_folding_limits(&[2, 15, 13, 39], &[1, 1, 1, 1], 67),
        [2, 15, 13, 1]
    );
    assert_eq!(
        compact_folding_limits(&[20, 20, 10], &[4, 4, 4], 49),
        [4, 4, 10],
        "columns tied at the final water level relax symmetrically"
    );
    assert_eq!(
        compact_folding_limits(&[30, 30, 30], &[8, 8, 8], 20),
        [8, 8, 8],
        "full overflow relaxes every shrinkable column to its floor"
    );
    assert_eq!(
        compact_folding_limits(&[20, 15, 10], &[20, 5, 5], 40),
        [20, 5, 10],
        "a column already at its floor stays fixed while the next widest folds"
    );
}

#[rstest]
#[case::ellipsis_two_rows(Overflow::Ellipsis, None, 5, 25)]
#[case::ellipsis_capped(Overflow::Ellipsis, Some(2), 5, 25)]
#[case::fold_uncapped(Overflow::Fold, None, 4, 30)]
#[case::fold_capped(Overflow::Fold, Some(2), 4, 30)]
#[case::keep_words_capped(Overflow::KeepWords, Some(2), 4, 30)]
fn column_curve_event_sweep_matches_brute_force_at_every_width(
    #[case] overflow: Overflow,
    #[case] cap: Option<u16>,
    #[case] lower: u16,
    #[case] upper: u16,
) {
    let ctx = Context::new(80);
    let max_lines = cap.and_then(NonZeroU16::new);
    let wide_10 = "a".repeat(10);
    let wide_20 = "b".repeat(20);
    let wide_25 = "c".repeat(25);
    let multi_line = [String::from("short"), wide_10.clone(), wide_25].join("\n");
    let profiles: Vec<_> = [
        wide_10.as_str(),
        wide_20.as_str(),
        multi_line.as_str(),
        "aaaa bbbb cccc dddd eeee ffff",
        "日本語テスト mixed emoji ✔ words",
    ]
    .into_iter()
    .map(|raw| Text::plain(raw).wrap_profile(&ctx, overflow))
    .collect();

    let curve = ColumnCurve::build(
        0,
        lower,
        upper,
        &profiles,
        HeaderPresence::Absent,
        max_lines,
    );

    for width in lower..=upper {
        let eval = curve.at(width);
        let mut expected_heights = Vec::with_capacity(profiles.len());
        let mut expected_capped = 0_u32;
        let mut expected_folded = 0_u32;
        let mut expected_lines = 0_u32;
        let mut expected_truncated = 0_u32;
        for profile in &profiles {
            let m = eval_cell_metrics(profile, width, max_lines);
            expected_heights.push(m.wrap.lines);
            expected_capped += m.capped;
            expected_folded += m.folds;
            expected_lines += m.wrap.lines;
            expected_truncated += m.wrap.truncated_cells;
        }
        assert_eq!(eval.heights, expected_heights.as_slice(), "width={width}");
        assert_eq!(eval.capped, expected_capped, "capped at width={width}");
        assert_eq!(eval.folded, expected_folded, "folded at width={width}");
        assert_eq!(eval.total_lines, expected_lines, "lines at width={width}");
        assert_eq!(
            eval.truncated, expected_truncated,
            "truncated at width={width}"
        );
    }
}
