//! Height-minimizing table column width allocation (`WidthBalance::Compact`).
//!
//! Solves width allocation for flexible columns bounded by `[lower[j],
//! upper[j]]` within a fixed content budget `available`:
//!
//! - When two columns are flexible, evaluates every exact elementary interval
//!   formed by both columns' [`ColumnCurve`] breakpoints and selects the global
//!   lexicographic optimum of `(total_height, total_cell_lines,
//!   total_truncated_cells, sum_sq_widths)`.
//! - When three or more columns are flexible, runs Hurst-Marriott-Moulder
//!   steepest marginal-gain allocation over exact breakpoints (breaking
//!   co-maximum row ties before filling leftover slack evenly) followed by
//!   exact pairwise 2-opt sweeps until convergence.

mod pair;

use std::cmp::Ordering;

use self::pair::{refine_pairs, solve_pair};
use super::{
    Extent, Framing, WidthBalance, compact_folding_limits, curve::ColumnCurve, excess, solve,
};

/// Bounds resolved before running height-minimizing compact allocation.
pub(crate) enum CompactBounds {
    /// Widths are already uniquely decided without profiling any cells.
    Resolved(Vec<u16>),
    /// Two or more columns can trade width inside `[lower[j], upper[j]]`.
    Optimize { lower: Vec<u16>, upper: Vec<u16> },
}

/// Decides whether `WidthBalance::Compact` can return immediately in `O(C)`
/// or needs cell wrap curves over `[lower, upper]`.
pub(crate) fn bounds(extents: &[Extent], available: u16, framing: Framing) -> CompactBounds {
    let naturals: Vec<u16> = extents.iter().map(|extent| extent.natural).collect();
    let fits_naturally = excess(&naturals, available) == 0;
    let custom_shares = extents
        .windows(2)
        .any(|pair| matches!(pair, [left, right] if left.share != right.share));
    match (fits_naturally, custom_shares) {
        (true, _) => return CompactBounds::Resolved(naturals),
        (false, true) => {
            return CompactBounds::Resolved(solve(
                extents,
                available,
                framing,
                WidthBalance::WidestFirst,
            ));
        }
        (false, false) => {}
    }
    let minimums: Vec<u16> = extents
        .iter()
        .map(|extent| extent.limit(Framing::Unframed))
        .collect();
    let lower = if excess(&minimums, available) == 0 {
        minimums
    } else {
        match framing {
            Framing::Unframed => return CompactBounds::Resolved(minimums),
            Framing::Framed => {
                let floors: Vec<u16> = extents
                    .iter()
                    .map(|extent| extent.limit(Framing::Framed))
                    .collect();
                let limits = compact_folding_limits(&minimums, &floors, available);
                if excess(&limits, available) > 0 {
                    return CompactBounds::Resolved(limits);
                }
                limits
            }
        }
    };
    let lower_sum: u64 = lower.iter().map(|&w| u64::from(w)).sum();
    let slack = u64::from(available).saturating_sub(lower_sum);
    let flexible: Vec<usize> = lower
        .iter()
        .zip(&naturals)
        .enumerate()
        .filter(|&(_, (&lo, &hi))| lo < hi)
        .map(|(index, _)| index)
        .collect();
    match flexible.as_slice() {
        [] => CompactBounds::Resolved(lower),
        &[only] => {
            let mut widths = lower;
            if let (Some(slot), Some(&cap)) = (widths.get_mut(only), naturals.get(only)) {
                let added = u16::try_from(slack).unwrap_or(u16::MAX);
                *slot = slot.saturating_add(added).min(cap);
            }
            CompactBounds::Resolved(widths)
        }
        _ => CompactBounds::Optimize {
            lower,
            upper: naturals,
        },
    }
}

/// Solves compact column widths by optimizing over `curves` given `lower`
/// bounds for all columns, `base_row_heights` from fixed columns, and total
/// content budget `available`.
pub(crate) fn optimize(
    lower: &[u16],
    available: u16,
    base_row_heights: &[u32],
    curves: &[ColumnCurve],
) -> Vec<u16> {
    let mut widths = lower.to_vec();
    let lower_sum: u64 = lower.iter().map(|&w| u64::from(w)).sum();
    let slack = u64::from(available).saturating_sub(lower_sum);
    let flex_lower: u64 = curves.iter().map(|curve| u64::from(curve.lower)).sum();
    let flex_budget = u16::try_from(flex_lower.saturating_add(slack)).unwrap_or(u16::MAX);

    let assigned = match curves {
        [] => Vec::new(),
        [only] => vec![only.upper.min(flex_budget)],
        [first, second] => {
            let mut events = Vec::new();
            let pair = solve_pair(first, second, base_row_heights, flex_budget, &mut events);
            vec![pair.width_a, pair.width_b]
        }
        many => solve_many(many, base_row_heights, slack),
    };

    for (curve, width) in curves.iter().zip(assigned) {
        if let Some(slot) = widths.get_mut(curve.col_index) {
            *slot = width;
        }
    }
    widths
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct MarginalStep {
    col: usize,
    target_width: u16,
    delta_width: u64,
    capped_saved: u64,
    folded_saved: u64,
    height_saved: u64,
    ties_broken: u64,
    lines_saved: u64,
    trunc_saved: u64,
}

impl MarginalStep {
    fn tier(self) -> u8 {
        match (
            self.capped_saved > 0,
            self.folded_saved > 0,
            self.height_saved > 0,
            self.ties_broken > 0,
            self.lines_saved > 0,
        ) {
            (true, _, _, _, _) => 5,
            (false, true, _, _, _) => 4,
            (false, false, true, _, _) => 3,
            (false, false, false, true, _) => 2,
            (false, false, false, false, true) => 1,
            (false, false, false, false, false) => 0,
        }
    }

    fn is_better_than(self, other: Self) -> bool {
        let compare_ratio = |num_a: u64, num_b: u64| {
            u128::from(num_a)
                .saturating_mul(u128::from(other.delta_width))
                .cmp(&u128::from(num_b).saturating_mul(u128::from(self.delta_width)))
        };
        self.tier()
            .cmp(&other.tier())
            .then_with(|| compare_ratio(self.capped_saved, other.capped_saved))
            .then_with(|| compare_ratio(self.folded_saved, other.folded_saved))
            .then_with(|| compare_ratio(self.height_saved, other.height_saved))
            .then_with(|| compare_ratio(self.ties_broken, other.ties_broken))
            .then_with(|| compare_ratio(self.lines_saved, other.lines_saved))
            .then_with(|| compare_ratio(self.trunc_saved, other.trunc_saved))
            .then_with(|| other.delta_width.cmp(&self.delta_width))
            .then_with(|| other.col.cmp(&self.col))
            == Ordering::Greater
    }
}

struct RowExtremes {
    row_floors: Vec<u32>,
    max1: Vec<u32>,
    max2: Vec<u32>,
    max_count: Vec<u32>,
}

impl RowExtremes {
    fn new(row_count: usize) -> Self {
        Self {
            row_floors: vec![0_u32; row_count],
            max1: vec![0_u32; row_count],
            max2: vec![0_u32; row_count],
            max_count: vec![0_u32; row_count],
        }
    }

    fn recompute(
        &mut self,
        base_row_heights: &[u32],
        curves: &[ColumnCurve],
        widths: &[u16],
        slack: u64,
    ) {
        self.row_floors.copy_from_slice(base_row_heights);
        for (curve, &width) in curves.iter().zip(widths) {
            let reachable = u64::from(width)
                .saturating_add(slack)
                .min(u64::from(curve.upper));
            let at_reachable = curve.at(u16::try_from(reachable).unwrap_or(curve.upper));
            for (floor, &height) in self.row_floors.iter_mut().zip(at_reachable.heights) {
                *floor = (*floor).max(height);
            }
        }
        self.max1.copy_from_slice(&self.row_floors);
        self.max2.copy_from_slice(&self.row_floors);
        self.max_count.fill(0);

        for (curve, &width) in curves.iter().zip(widths) {
            let eval = curve.at(width);
            for (row_index, &height) in eval.heights.iter().enumerate() {
                if let (Some(m1), Some(m2), Some(count)) = (
                    self.max1.get_mut(row_index),
                    self.max2.get_mut(row_index),
                    self.max_count.get_mut(row_index),
                ) {
                    match height.cmp(m1) {
                        Ordering::Greater => {
                            *m2 = *m1;
                            *m1 = height;
                            *count = 1;
                        }
                        Ordering::Equal => {
                            *count = count.saturating_add(1);
                        }
                        Ordering::Less => {
                            *m2 = (*m2).max(height);
                        }
                    }
                }
            }
        }
    }
}

fn solve_many(curves: &[ColumnCurve], base_row_heights: &[u32], mut slack: u64) -> Vec<u16> {
    let mut widths: Vec<u16> = curves.iter().map(|curve| curve.lower).collect();
    let mut extremes = RowExtremes::new(base_row_heights.len());

    while slack > 0 {
        extremes.recompute(base_row_heights, curves, &widths, slack);
        let Some(step) = best_marginal_step(curves, &widths, &extremes, slack) else {
            water_fill_slack(&mut widths, curves, slack);
            break;
        };
        if let Some(slot) = widths.get_mut(step.col) {
            *slot = step.target_width;
        }
        slack = slack.saturating_sub(step.delta_width);
    }

    refine_pairs(curves, base_row_heights, &mut widths);
    widths
}

fn best_marginal_step(
    curves: &[ColumnCurve],
    widths: &[u16],
    extremes: &RowExtremes,
    slack: u64,
) -> Option<MarginalStep> {
    let mut best: Option<MarginalStep> = None;
    for (col, (curve, &current_width)) in curves.iter().zip(widths).enumerate() {
        let current = curve.at(current_width);
        let start = curve.widths.partition_point(|&w| w <= current_width);
        let Some(remaining) = curve.widths.get(start..) else {
            continue;
        };
        for (offset, &target_width) in remaining.iter().enumerate() {
            let delta_width = u64::from(target_width - current_width);
            if delta_width > slack {
                break;
            }
            let next = curve.at_index(start + offset);
            let capped_saved = u64::from(current.capped.saturating_sub(next.capped));
            let folded_saved = u64::from(current.folded.saturating_sub(next.folded));
            let lines_saved = u64::from(current.total_lines.saturating_sub(next.total_lines));
            let trunc_saved = u64::from(current.truncated.saturating_sub(next.truncated));
            if (capped_saved, folded_saved, lines_saved, trunc_saved) == (0, 0, 0, 0) {
                continue;
            }
            if let Some(incumbent) = best {
                // Exact upper bound: for every row, height reduction and
                // tie-breaks are bounded by `lines_saved`, and `is_better_than`
                // is monotone non-decreasing in both fields.
                let optimistic = MarginalStep {
                    col,
                    target_width,
                    delta_width,
                    capped_saved,
                    folded_saved,
                    height_saved: lines_saved,
                    ties_broken: lines_saved,
                    lines_saved,
                    trunc_saved,
                };
                if !optimistic.is_better_than(incumbent) {
                    continue;
                }
            }
            let (height_saved, ties_broken) = if lines_saved == 0 {
                (0, 0)
            } else {
                row_gain(current.heights, next.heights, extremes)
            };
            let candidate = MarginalStep {
                col,
                target_width,
                delta_width,
                capped_saved,
                folded_saved,
                height_saved,
                ties_broken,
                lines_saved,
                trunc_saved,
            };
            if best.is_none_or(|incumbent| candidate.is_better_than(incumbent)) {
                best = Some(candidate);
            }
        }
    }
    best
}

fn row_gain(old_heights: &[u32], new_heights: &[u32], extremes: &RowExtremes) -> (u64, u64) {
    let mut height_saved: u64 = 0;
    let mut ties_broken: u64 = 0;
    for (row_index, (&old_h, &new_h)) in old_heights.iter().zip(new_heights).enumerate() {
        if let (Some(&m1), Some(&floor_h)) = (
            extremes.max1.get(row_index),
            extremes.row_floors.get(row_index),
        ) && new_h < old_h
            && old_h == m1
            && m1 > floor_h
        {
            let m2 = extremes.max2.get(row_index).copied().unwrap_or(1);
            let count = extremes.max_count.get(row_index).copied().unwrap_or(1);
            if count == 1 {
                height_saved =
                    height_saved.saturating_add(u64::from(m1.saturating_sub(new_h.max(m2))));
            } else {
                ties_broken = ties_broken.saturating_add(1);
            }
        }
    }
    (height_saved, ties_broken)
}

fn water_fill_slack(widths: &mut [u16], curves: &[ColumnCurve], mut slack: u64) {
    while slack > 0 {
        let min_width = widths
            .iter()
            .zip(curves)
            .filter(|&(&w, curve)| w < curve.upper)
            .map(|(&w, _)| w)
            .min();
        let Some(floor) = min_width else {
            return;
        };
        let next_cap = widths
            .iter()
            .zip(curves)
            .filter(|&(&w, curve)| w < curve.upper)
            .map(|(&w, curve)| if w == floor { curve.upper } else { w })
            .min()
            .unwrap_or_else(|| floor.saturating_add(1));
        let group: Vec<usize> = widths
            .iter()
            .zip(curves)
            .enumerate()
            .filter(|&(_, (&w, curve))| w == floor && w < curve.upper)
            .map(|(index, _)| index)
            .collect();
        let members = u64::try_from(group.len()).unwrap_or(u64::MAX);
        let step_cells = u64::from(next_cap.saturating_sub(floor)).saturating_mul(members);
        if slack >= step_cells {
            for &index in &group {
                if let Some(slot) = widths.get_mut(index) {
                    *slot = next_cap;
                }
            }
            slack -= step_cells;
        } else {
            let each = u16::try_from(slack / members).unwrap_or(u16::MAX);
            let extra = usize::try_from(slack % members).unwrap_or(usize::MAX);
            for &index in &group {
                if let Some(slot) = widths.get_mut(index) {
                    *slot = slot.saturating_add(each);
                }
            }
            for &index in group.iter().take(extra) {
                if let Some(slot) = widths.get_mut(index) {
                    *slot = slot.saturating_add(1);
                }
            }
            return;
        }
    }
}
