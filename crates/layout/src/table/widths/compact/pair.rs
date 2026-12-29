//! Exact two-column optimal split and pairwise 2-opt refinement for
//! [`WidthBalance::Compact`](crate::WidthBalance::Compact).

use std::cmp::Ordering;

use crate::table::widths::curve::ColumnCurve;

/// Maximum pairwise 2-opt refinement sweeps for three or more flexible columns.
const MAX_REFINEMENT_SWEEPS: usize = 16;

/// Lexicographic optimization score (smaller is strictly better).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(super) struct Score {
    pub(super) total_capped: u64,
    pub(super) total_folded: u64,
    pub(super) total_height: u64,
    pub(super) total_cell_lines: u64,
    pub(super) total_truncated: u64,
    pub(super) sum_sq_widths: u64,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct PairChoice {
    pub(super) width_a: u16,
    pub(super) width_b: u16,
    pub(super) score: Score,
}

pub(super) fn eval_pair(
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
pub(super) fn solve_pair(
    curve_a: &ColumnCurve,
    curve_b: &ColumnCurve,
    row_floors: &[u32],
    pair_budget: u16,
    events: &mut Vec<u16>,
) -> PairChoice {
    let min_a = curve_a.lower.max(pair_budget.saturating_sub(curve_b.upper));
    let max_a = curve_a.upper.min(pair_budget.saturating_sub(curve_b.lower));
    events.clear();
    events.reserve(curve_a.widths.len() + curve_b.widths.len() * 2 + 2);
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

pub(super) fn refine_pairs(curves: &[ColumnCurve], base_row_heights: &[u32], widths: &mut [u16]) {
    let count = curves.len();
    let mut row_floors = vec![1_u32; base_row_heights.len()];
    let mut events = Vec::new();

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
                let best = solve_pair(curve_a, curve_b, &row_floors, pair_budget, &mut events);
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
