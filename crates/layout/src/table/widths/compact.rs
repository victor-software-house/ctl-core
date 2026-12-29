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

use std::cmp::Ordering;

use super::{
    Extent, Framing, WidthBalance, compact_folding_limits, curve::ColumnCurve, excess, solve,
};

/// Maximum pairwise 2-opt refinement sweeps for three or more flexible columns.
const MAX_REFINEMENT_SWEEPS: usize = 16;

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

/// Lexicographic optimization score (smaller is strictly better).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
struct Score {
    total_capped: u64,
    total_folded: u64,
    total_height: u64,
    total_cell_lines: u64,
    total_truncated: u64,
    sum_sq_widths: u64,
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
            let pair = solve_pair(first, second, base_row_heights, flex_budget);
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

#[derive(Clone, Copy, Debug)]
struct PairChoice {
    width_a: u16,
    width_b: u16,
    score: Score,
}

fn eval_pair(
    curve_a: &ColumnCurve,
    curve_b: &ColumnCurve,
    row_floors: &[u32],
    width_a: u16,
    width_b: u16,
) -> PairChoice {
    let eval_a = curve_a.at(width_a);
    let eval_b = curve_b.at(width_b);
    let total_height: u64 = row_floors
        .iter()
        .zip(eval_a.heights)
        .zip(eval_b.heights)
        .map(|((&floor, &ha), &hb)| u64::from(floor.max(ha).max(hb)))
        .sum();
    let sum_sq_widths = u64::from(width_a)
        .saturating_mul(u64::from(width_a))
        .saturating_add(u64::from(width_b).saturating_mul(u64::from(width_b)));
    PairChoice {
        width_a,
        width_b,
        score: Score {
            total_capped: u64::from(eval_a.capped).saturating_add(u64::from(eval_b.capped)),
            total_folded: u64::from(eval_a.folded).saturating_add(u64::from(eval_b.folded)),
            total_height,
            total_cell_lines: u64::from(eval_a.total_lines)
                .saturating_add(u64::from(eval_b.total_lines)),
            total_truncated: u64::from(eval_a.truncated)
                .saturating_add(u64::from(eval_b.truncated)),
            sum_sq_widths,
        },
    }
}

/// Finds the exact globally optimal integer split `(width_a, width_b)` summing
/// to `pair_budget` across every elementary breakpoint interval of both curves.
fn solve_pair(
    curve_a: &ColumnCurve,
    curve_b: &ColumnCurve,
    row_floors: &[u32],
    pair_budget: u16,
) -> PairChoice {
    let min_a = curve_a.lower.max(pair_budget.saturating_sub(curve_b.upper));
    let max_a = curve_a.upper.min(pair_budget.saturating_sub(curve_b.lower));
    let mut events = Vec::with_capacity(curve_a.widths.len() + curve_b.widths.len() * 2 + 2);
    events.push(min_a);
    events.push(max_a);
    for &bw in &curve_a.widths {
        if (min_a..=max_a).contains(&bw) {
            events.push(bw);
        }
    }
    for &bw in &curve_b.widths {
        if let Some(comp) = pair_budget.checked_sub(bw) {
            if (min_a..=max_a).contains(&comp) {
                events.push(comp);
            }
            let after = comp.saturating_add(1);
            if (min_a..=max_a).contains(&after) {
                events.push(after);
            }
        }
    }
    events.sort_unstable();
    events.dedup();

    let half_low = pair_budget / 2;
    let half_high = pair_budget.div_ceil(2);
    let mut best = eval_pair(
        curve_a,
        curve_b,
        row_floors,
        min_a,
        pair_budget.saturating_sub(min_a),
    );

    let mut consider = |candidate_a: u16| {
        let candidate_b = pair_budget.saturating_sub(candidate_a);
        let choice = eval_pair(curve_a, curve_b, row_floors, candidate_a, candidate_b);
        let better = match choice.score.cmp(&best.score) {
            Ordering::Less => true,
            Ordering::Equal => choice.width_a > best.width_a,
            Ordering::Greater => false,
        };
        if better {
            best = choice;
        }
    };

    for pair in events.windows(2) {
        let [lo, next] = *pair else {
            continue;
        };
        let hi = next.saturating_sub(1).max(lo);
        consider(lo);
        if hi > lo {
            consider(hi);
        }
        let mid_low = half_low.clamp(lo, hi);
        if mid_low != lo && mid_low != hi {
            consider(mid_low);
        }
        let mid_high = half_high.clamp(lo, hi);
        if mid_high != lo && mid_high != hi && mid_high != mid_low {
            consider(mid_high);
        }
    }
    consider(max_a);
    best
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
    fn compute(
        base_row_heights: &[u32],
        curves: &[ColumnCurve],
        widths: &[u16],
        slack: u64,
    ) -> Self {
        let row_count = base_row_heights.len();
        let mut row_floors = base_row_heights.to_vec();
        for (curve, &width) in curves.iter().zip(widths) {
            let reachable = u64::from(width)
                .saturating_add(slack)
                .min(u64::from(curve.upper));
            let at_reachable = curve.at(u16::try_from(reachable).unwrap_or(curve.upper));
            for (floor, &height) in row_floors.iter_mut().zip(at_reachable.heights) {
                *floor = (*floor).max(height);
            }
        }
        let mut max1 = row_floors.clone();
        let mut max2 = row_floors.clone();
        let mut max_count = vec![0_u32; row_count];

        for (curve, &width) in curves.iter().zip(widths) {
            let eval = curve.at(width);
            for (row_index, &height) in eval.heights.iter().enumerate() {
                if let (Some(m1), Some(m2), Some(count)) = (
                    max1.get_mut(row_index),
                    max2.get_mut(row_index),
                    max_count.get_mut(row_index),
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
        Self {
            row_floors,
            max1,
            max2,
            max_count,
        }
    }
}

fn solve_many(curves: &[ColumnCurve], base_row_heights: &[u32], mut slack: u64) -> Vec<u16> {
    let mut widths: Vec<u16> = curves.iter().map(|curve| curve.lower).collect();

    while slack > 0 {
        let extremes = RowExtremes::compute(base_row_heights, curves, &widths, slack);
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
        for &target_width in &curve.widths {
            if target_width <= current_width {
                continue;
            }
            let delta_width = u64::from(target_width - current_width);
            if delta_width > slack {
                break;
            }
            let next = curve.at(target_width);
            let capped_saved = u64::from(current.capped.saturating_sub(next.capped));
            let folded_saved = u64::from(current.folded.saturating_sub(next.folded));
            let (height_saved, ties_broken) = row_gain(current.heights, next.heights, extremes);
            let lines_saved = u64::from(current.total_lines.saturating_sub(next.total_lines));
            let trunc_saved = u64::from(current.truncated.saturating_sub(next.truncated));
            if (
                capped_saved,
                folded_saved,
                height_saved,
                ties_broken,
                lines_saved,
                trunc_saved,
            ) == (0, 0, 0, 0, 0, 0)
            {
                continue;
            }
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

fn refine_pairs(curves: &[ColumnCurve], base_row_heights: &[u32], widths: &mut [u16]) {
    let count = curves.len();
    let mut row_floors = vec![1_u32; base_row_heights.len()];

    for _ in 0..MAX_REFINEMENT_SWEEPS {
        let mut improved = false;
        for a in 0..count {
            for b in (a + 1)..count {
                let (Some(curve_a), Some(curve_b), Some(&wa), Some(&wb)) =
                    (curves.get(a), curves.get(b), widths.get(a), widths.get(b))
                else {
                    continue;
                };
                row_floors.copy_from_slice(base_row_heights);
                for (other_idx, (other_curve, &other_w)) in
                    curves.iter().zip(widths.iter()).enumerate()
                {
                    if other_idx == a || other_idx == b {
                        continue;
                    }
                    let eval = other_curve.at(other_w);
                    for (floor, &height) in row_floors.iter_mut().zip(eval.heights) {
                        *floor = (*floor).max(height);
                    }
                }
                let pair_budget = wa.saturating_add(wb);
                let current = eval_pair(curve_a, curve_b, &row_floors, wa, wb);
                let best = solve_pair(curve_a, curve_b, &row_floors, pair_budget);
                if best.score < current.score {
                    if let Some(slot_a) = widths.get_mut(a) {
                        *slot_a = best.width_a;
                    }
                    if let Some(slot_b) = widths.get_mut(b) {
                        *slot_b = best.width_b;
                    }
                    improved = true;
                }
            }
        }
        if !improved {
            break;
        }
    }
}
