//! Precomputed per-column breakpoint curves for [`WidthBalance::Compact`](super::WidthBalance::Compact).

use std::num::{NonZeroU16, NonZeroU32};

use ctl_text::{Context, Overflow, Text, WrapMetrics, WrapProfile};

/// Maximum rows profiled deterministically so very large tables stay instant.
const MAX_PROFILED_ROWS: usize = 512;

/// Maximum distinct breakpoints retained per column curve.
const MAX_CURVE_POINTS: usize = 256;

/// Whether row `0` in the sampled grid is a header row (never capped by
/// `max_cell_lines`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum HeaderPresence {
    Present,
    Absent,
}

/// Borrowed table inputs needed to build per-column breakpoint curves.
pub(crate) struct CurveSpec<'a> {
    pub(crate) all_rows: &'a [&'a [Text]],
    pub(crate) overflows: &'a [Overflow],
    pub(crate) header: HeaderPresence,
    pub(crate) max_cell_lines: Option<NonZeroU16>,
    pub(crate) context: &'a Context,
}

/// Precomputed exact breakpoint curve for one flexible column over sampled
/// rows.
#[derive(Clone, Debug)]
pub(crate) struct ColumnCurve {
    pub(crate) col_index: usize,
    pub(crate) lower: u16,
    pub(crate) upper: u16,
    row_count: usize,
    pub(crate) widths: Vec<u16>,
    row_heights: Vec<u32>,
    capped: Vec<u32>,
    folded: Vec<u32>,
    total_lines: Vec<u32>,
    truncated: Vec<u32>,
    ellipsis_slope: Vec<u32>,
}

/// Exact evaluation of a [`ColumnCurve`] at one candidate width.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CurveEval<'a> {
    pub(crate) heights: &'a [u32],
    pub(crate) capped: u32,
    pub(crate) folded: u32,
    pub(crate) total_lines: u32,
    pub(crate) truncated: u32,
}

/// Sampled fixed-column row height floors and flexible column curves for one
/// table optimization problem.
pub(crate) struct CompactCurves {
    pub(crate) base_row_heights: Vec<u32>,
    pub(crate) curves: Vec<ColumnCurve>,
}

/// One cell's capped [`WrapMetrics`], whether `max_cell_lines` clipped it,
/// and its mid-segment fold breaks when unclipped.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CellMetrics {
    pub(crate) wrap: WrapMetrics,
    pub(crate) capped: u32,
    pub(crate) folds: u32,
}

/// Evaluates one cell's capped [`WrapMetrics`], line-cap clipping flag, and
/// unclipped mid-segment fold breaks at `width`.
///
/// Cells clipped by `cap` report `capped = 1` and `folds = 0`: the solver ranks
/// unclipping (`total_capped`) ahead of fold breaks (`total_folded`), so
/// narrowing a column can never reduce `total_folded` by hiding text past
/// `max_cell_lines`, and inevitably clipped cells never spend width on
/// invisible folds.
pub(crate) fn eval_cell_metrics(
    profile: &WrapProfile,
    width: u16,
    cap: Option<NonZeroU16>,
) -> CellMetrics {
    let (mut wrap, mut folds) = profile.metrics_with_folds(width);
    let mut capped = 0;
    if let Some(limit) = cap {
        let max_lines = NonZeroU32::from(limit).get();
        if wrap.lines > max_lines {
            wrap.truncated_cells = wrap.truncated_cells.saturating_add(wrap.lines - max_lines);
            wrap.lines = max_lines;
            capped = 1;
            folds = 0;
        }
    }
    CellMetrics {
        wrap,
        capped,
        folds,
    }
}

/// Builds fixed-column row floors and flexible [`ColumnCurve`]s from `spec`
/// and column bounds `[lower, upper]` within `available` content cells.
pub(crate) fn build_curves(
    spec: &CurveSpec<'_>,
    lower: &[u16],
    upper: &[u16],
    available: u16,
) -> CompactCurves {
    let row_indices = sampled_row_indices(spec.all_rows.len());
    let lower_sum: u64 = lower.iter().map(|&w| u64::from(w)).sum();
    let slack = u16::try_from(u64::from(available).saturating_sub(lower_sum)).unwrap_or(u16::MAX);
    let mut base_row_heights = vec![1_u32; row_indices.len()];
    let mut curves = Vec::new();
    let empty = Text::new();

    for (col_index, ((&lo, &hi), &overflow)) in
        lower.iter().zip(upper).zip(spec.overflows).enumerate()
    {
        if lo == hi {
            accumulate_fixed_heights(
                spec,
                &row_indices,
                col_index,
                lo,
                overflow,
                &empty,
                &mut base_row_heights,
            );
            continue;
        }
        let cells: Vec<WrapProfile> = row_indices
            .iter()
            .map(|&row_idx| {
                let cell = spec
                    .all_rows
                    .get(row_idx)
                    .and_then(|row| row.get(col_index))
                    .unwrap_or(&empty);
                cell.wrap_profile(spec.context, overflow)
            })
            .collect();
        let effective_upper = hi.min(lo.saturating_add(slack));
        curves.push(ColumnCurve::build(
            col_index,
            lo,
            effective_upper,
            &cells,
            spec.header,
            spec.max_cell_lines,
        ));
    }

    CompactCurves {
        base_row_heights,
        curves,
    }
}

fn accumulate_fixed_heights(
    spec: &CurveSpec<'_>,
    row_indices: &[usize],
    col_index: usize,
    width: u16,
    overflow: Overflow,
    empty: &Text,
    base_row_heights: &mut [u32],
) {
    for (sample_idx, &row_idx) in row_indices.iter().enumerate() {
        let cell = spec
            .all_rows
            .get(row_idx)
            .and_then(|row| row.get(col_index))
            .unwrap_or(empty);
        let row_cap = match (spec.header, sample_idx) {
            (HeaderPresence::Present, 0) => None,
            (HeaderPresence::Present | HeaderPresence::Absent, _) => spec.max_cell_lines,
        };
        let metrics = eval_cell_metrics(&cell.wrap_profile(spec.context, overflow), width, row_cap);
        if let Some(slot) = base_row_heights.get_mut(sample_idx) {
            *slot = (*slot).max(metrics.wrap.lines);
        }
    }
}

/// Returns deterministic row indices covering all rows when `total_rows <= 512`
/// or evenly spaced samples (always including the first and last row)
/// otherwise.
fn sampled_row_indices(total_rows: usize) -> Vec<usize> {
    if total_rows <= MAX_PROFILED_ROWS {
        return (0..total_rows).collect();
    }
    let last = total_rows - 1;
    let span = MAX_PROFILED_ROWS - 1;
    (0..MAX_PROFILED_ROWS)
        .map(|slot| slot.saturating_mul(last) / span)
        .collect()
}

impl ColumnCurve {
    /// Builds the exact piecewise breakpoint curve for one flexible column
    /// across `[lower, upper]`.
    pub(crate) fn build(
        col_index: usize,
        lower: u16,
        upper: u16,
        cells: &[WrapProfile],
        header: HeaderPresence,
        max_cell_lines: Option<NonZeroU16>,
    ) -> Self {
        let row_count = cells.len();
        let mut widths = Vec::new();
        let mut row_heights = Vec::new();
        let mut capped = Vec::new();
        let mut folded = Vec::new();
        let mut total_lines = Vec::new();
        let mut truncated = Vec::new();
        let mut ellipsis_slope = Vec::new();
        let mut scratch = vec![0_u32; row_count];

        let mut width = lower;
        loop {
            let mut sum_capped: u32 = 0;
            let mut sum_folded: u32 = 0;
            let mut sum_lines: u32 = 0;
            let mut sum_trunc: u32 = 0;
            let mut sum_slope: u32 = 0;
            let mut next_width: Option<u16> = None;

            for (row_index, (cell, slot)) in cells.iter().zip(&mut scratch).enumerate() {
                let row_cap = match (header, row_index) {
                    (HeaderPresence::Present, 0) => None,
                    (HeaderPresence::Present | HeaderPresence::Absent, _) => max_cell_lines,
                };
                let CellMetrics {
                    wrap,
                    capped: cell_capped,
                    folds,
                } = eval_cell_metrics(cell, width, row_cap);
                *slot = wrap.lines;
                sum_capped = sum_capped.saturating_add(cell_capped);
                sum_folded = sum_folded.saturating_add(folds);
                sum_lines = sum_lines.saturating_add(wrap.lines);
                sum_trunc = sum_trunc.saturating_add(wrap.truncated_cells);
                sum_slope = sum_slope.saturating_add(wrap.truncated_lines);
                if let Some(candidate) = wrap.next_width.filter(|&cand| cand <= upper) {
                    next_width = Some(next_width.map_or(candidate, |best| best.min(candidate)));
                }
            }

            let changed = widths.is_empty()
                || capped.last().copied() != Some(sum_capped)
                || folded.last().copied() != Some(sum_folded)
                || total_lines.last().copied() != Some(sum_lines)
                || truncated.last().copied() != Some(sum_trunc)
                || ellipsis_slope.last().copied() != Some(sum_slope)
                || row_heights
                    .len()
                    .checked_sub(row_count)
                    .and_then(|start| row_heights.get(start..))
                    != Some(scratch.as_slice());

            if changed {
                widths.push(width);
                row_heights.extend_from_slice(&scratch);
                capped.push(sum_capped);
                folded.push(sum_folded);
                total_lines.push(sum_lines);
                truncated.push(sum_trunc);
                ellipsis_slope.push(sum_slope);
            }

            if width >= upper {
                break;
            }
            let Some(next) = next_width else {
                break;
            };
            width = if widths.len() >= MAX_CURVE_POINTS {
                upper
            } else {
                next.max(width.saturating_add(1)).min(upper)
            };
        }

        Self {
            col_index,
            lower,
            upper,
            row_count,
            widths,
            row_heights,
            capped,
            folded,
            total_lines,
            truncated,
            ellipsis_slope,
        }
    }

    /// Evaluates the exact heights, capped cell count, folded break count,
    /// total cell lines, and truncated cells at `width` in `O(log P)` time
    /// with zero allocations.
    pub(crate) fn at(&self, width: u16) -> CurveEval<'_> {
        let index = self
            .widths
            .partition_point(|&breakpoint| breakpoint <= width)
            .saturating_sub(1);
        let base_width = self.widths.get(index).copied().unwrap_or(self.lower);
        let delta = u32::from(width.saturating_sub(base_width));
        let start = index.saturating_mul(self.row_count);
        let end = start.saturating_add(self.row_count);
        let heights = self.row_heights.get(start..end).unwrap_or(&[]);
        let capped = self.capped.get(index).copied().unwrap_or(0);
        let folded = self.folded.get(index).copied().unwrap_or(0);
        let lines = self.total_lines.get(index).copied().unwrap_or(0);
        let base_trunc = self.truncated.get(index).copied().unwrap_or(0);
        let slope = self.ellipsis_slope.get(index).copied().unwrap_or(0);
        CurveEval {
            heights,
            capped,
            folded,
            total_lines: lines,
            truncated: base_trunc.saturating_sub(slope.saturating_mul(delta)),
        }
    }
}
