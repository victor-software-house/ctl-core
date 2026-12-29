//! Precomputed per-column breakpoint curves for [`WidthBalance::Compact`](super::WidthBalance::Compact).

use std::{
    cmp::Reverse,
    collections::BinaryHeap,
    num::{NonZeroU16, NonZeroU32},
};

use ctl_text::{Context, Overflow, Text, WrapMetrics, WrapProfile};

/// Maximum rows profiled deterministically so very tall tables stay fast
/// while keeping every typical CLI table (`<= 256` rows) 100% exact.
const MAX_PROFILED_ROWS: usize = 256;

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

/// Returns deterministic row indices covering all rows when
/// `total_rows <= MAX_PROFILED_ROWS`, or a low-discrepancy golden-ratio
/// sample (always including the first and last row) otherwise.
///
/// Using a step coprime to `total_rows - 2` avoids periodic aliasing with
/// power-of-two or small-modulo row patterns while staying 100% deterministic
/// and producing strictly sorted, distinct indices.
fn sampled_row_indices(total_rows: usize) -> Vec<usize> {
    if total_rows <= MAX_PROFILED_ROWS {
        return (0..total_rows).collect();
    }
    let inner = total_rows - 2;
    let step = coprime_golden_step(inner);
    let mut indices = Vec::with_capacity(MAX_PROFILED_ROWS);
    indices.push(0);
    indices.push(total_rows - 1);
    let mut cursor = 0_usize;
    for _ in 0..(MAX_PROFILED_ROWS - 2) {
        cursor = (cursor + step) % inner;
        indices.push(1 + cursor);
    }
    indices.sort_unstable();
    indices
}

const fn gcd(mut a: usize, mut b: usize) -> usize {
    while b != 0 {
        let rem = a % b;
        a = b;
        b = rem;
    }
    a
}

/// Nearest integer to `span / phi` (`~0.618034 * span`) that is coprime to
/// `span`, guaranteeing an alias-free full-period cycle over `0..span`.
const fn coprime_golden_step(span: usize) -> usize {
    if span <= 2 {
        return 1;
    }
    // 618_034 / 1_000_000 ≈ (sqrt(5) - 1) / 2.
    let mut step = span.saturating_mul(618_034) / 1_000_000;
    if step == 0 || step >= span {
        step = 1;
    }
    while gcd(step, span) != 1 {
        step = if step + 1 < span { step + 1 } else { 1 };
    }
    step
}

struct CurveAccumulator {
    curve: ColumnCurve,
    sum_capped: u32,
    sum_folded: u32,
    sum_lines: u32,
    sum_trunc: u32,
    sum_slope: u32,
    row_changed: bool,
    scratch: Vec<u32>,
}

impl CurveAccumulator {
    fn new(col_index: usize, lower: u16, upper: u16, row_count: usize) -> Self {
        Self {
            curve: ColumnCurve {
                col_index,
                lower,
                upper,
                row_count,
                widths: Vec::new(),
                row_heights: Vec::new(),
                capped: Vec::new(),
                folded: Vec::new(),
                total_lines: Vec::new(),
                truncated: Vec::new(),
                ellipsis_slope: Vec::new(),
            },
            sum_capped: 0,
            sum_folded: 0,
            sum_lines: 0,
            sum_trunc: 0,
            sum_slope: 0,
            row_changed: true,
            scratch: vec![0_u32; row_count],
        }
    }

    fn add_cell(&mut self, row_index: usize, metrics: CellMetrics) {
        if let Some(slot) = self.scratch.get_mut(row_index) {
            *slot = metrics.wrap.lines;
        }
        self.sum_capped = self.sum_capped.saturating_add(metrics.capped);
        self.sum_folded = self.sum_folded.saturating_add(metrics.folds);
        self.sum_lines = self.sum_lines.saturating_add(metrics.wrap.lines);
        self.sum_trunc = self.sum_trunc.saturating_add(metrics.wrap.truncated_cells);
        self.sum_slope = self.sum_slope.saturating_add(metrics.wrap.truncated_lines);
    }

    fn advance_width(&mut self, elapsed: u32) {
        self.sum_trunc = self
            .sum_trunc
            .saturating_sub(self.sum_slope.saturating_mul(elapsed));
    }

    fn reset_totals(&mut self) {
        self.sum_capped = 0;
        self.sum_folded = 0;
        self.sum_lines = 0;
        self.sum_trunc = 0;
        self.sum_slope = 0;
        self.row_changed = false;
    }

    fn replace_cell(&mut self, row_index: usize, old: CellMetrics, next: CellMetrics) {
        self.sum_capped = self.sum_capped.saturating_sub(old.capped);
        self.sum_folded = self.sum_folded.saturating_sub(old.folds);
        self.sum_lines = self.sum_lines.saturating_sub(old.wrap.lines);
        self.sum_trunc = self.sum_trunc.saturating_sub(old.wrap.truncated_cells);
        self.sum_slope = self.sum_slope.saturating_sub(old.wrap.truncated_lines);
        self.add_cell(row_index, next);
        self.row_changed |= next.wrap.lines != old.wrap.lines;
    }

    fn record_if_changed(&mut self, width: u16) {
        let changed = self.curve.widths.is_empty()
            || self.row_changed
            || self.curve.capped.last().copied() != Some(self.sum_capped)
            || self.curve.folded.last().copied() != Some(self.sum_folded)
            || self.curve.total_lines.last().copied() != Some(self.sum_lines)
            || self.curve.truncated.last().copied() != Some(self.sum_trunc)
            || self.curve.ellipsis_slope.last().copied() != Some(self.sum_slope);
        self.row_changed = false;
        if changed {
            self.curve.widths.push(width);
            self.curve.row_heights.extend_from_slice(&self.scratch);
            self.curve.capped.push(self.sum_capped);
            self.curve.folded.push(self.sum_folded);
            self.curve.total_lines.push(self.sum_lines);
            self.curve.truncated.push(self.sum_trunc);
            self.curve.ellipsis_slope.push(self.sum_slope);
        }
    }

    fn finish(self) -> ColumnCurve {
        self.curve
    }
}

fn row_cap_for(
    header: HeaderPresence,
    row_index: usize,
    max_cell_lines: Option<NonZeroU16>,
) -> Option<NonZeroU16> {
    match (header, row_index) {
        (HeaderPresence::Present, 0) => None,
        (HeaderPresence::Present | HeaderPresence::Absent, _) => max_cell_lines,
    }
}

impl ColumnCurve {
    /// Builds the exact piecewise breakpoint curve for one flexible column
    /// across `[lower, upper]` using an event heap so only cells whose wrap or
    /// truncation breakpoint lands on a width are re-evaluated.
    pub(crate) fn build(
        col_index: usize,
        lower: u16,
        upper: u16,
        cells: &[WrapProfile],
        header: HeaderPresence,
        max_cell_lines: Option<NonZeroU16>,
    ) -> Self {
        let mut acc = CurveAccumulator::new(col_index, lower, upper, cells.len());
        let mut states: Vec<(u16, CellMetrics)> = Vec::with_capacity(cells.len());
        let mut pending: BinaryHeap<Reverse<(u16, usize)>> = BinaryHeap::with_capacity(cells.len());

        for (row_index, cell) in cells.iter().enumerate() {
            let metrics =
                eval_cell_metrics(cell, lower, row_cap_for(header, row_index, max_cell_lines));
            acc.add_cell(row_index, metrics);
            if lower < upper
                && let Some(cand) = metrics.wrap.next_width.filter(|&w| w <= upper)
            {
                pending.push(Reverse((cand.max(lower.saturating_add(1)), row_index)));
            }
            states.push((lower, metrics));
        }
        acc.record_if_changed(lower);

        let mut swept_width = lower;
        while let Some(&Reverse((next_w, _))) = pending.peek() {
            if acc.curve.widths.len() >= MAX_CURVE_POINTS {
                acc.reset_totals();
                for (row_index, (cell, (_, prev))) in cells.iter().zip(&states).enumerate() {
                    let next = eval_cell_metrics(
                        cell,
                        upper,
                        row_cap_for(header, row_index, max_cell_lines),
                    );
                    acc.row_changed |= next.wrap.lines != prev.wrap.lines;
                    acc.add_cell(row_index, next);
                }
                acc.record_if_changed(upper);
                break;
            }
            let width = next_w;
            acc.advance_width(u32::from(width.saturating_sub(swept_width)));
            swept_width = width;

            while let Some(&Reverse((event_w, row_index))) = pending.peek() {
                if event_w != width {
                    break;
                }
                pending.pop();
                let (Some(cell), Some(state_slot)) =
                    (cells.get(row_index), states.get_mut(row_index))
                else {
                    continue;
                };
                let (old_width, mut old) = *state_slot;
                let cell_elapsed = u32::from(width.saturating_sub(old_width));
                old.wrap.truncated_cells = old
                    .wrap
                    .truncated_cells
                    .saturating_sub(old.wrap.truncated_lines.saturating_mul(cell_elapsed));
                let next =
                    eval_cell_metrics(cell, width, row_cap_for(header, row_index, max_cell_lines));
                *state_slot = (width, next);
                acc.replace_cell(row_index, old, next);
                if width < upper
                    && let Some(cand) = next.wrap.next_width.filter(|&w| w <= upper)
                {
                    pending.push(Reverse((cand.max(width.saturating_add(1)), row_index)));
                }
            }

            acc.record_if_changed(width);
            if width >= upper {
                break;
            }
        }

        acc.finish()
    }

    /// Evaluates the curve directly at breakpoint slot `index` (`delta == 0`)
    /// in `O(1)` time with zero allocations.
    pub(crate) fn at_index(&self, index: usize) -> CurveEval<'_> {
        let start = index.saturating_mul(self.row_count);
        let end = start.saturating_add(self.row_count);
        CurveEval {
            heights: self.row_heights.get(start..end).unwrap_or(&[]),
            capped: self.capped.get(index).copied().unwrap_or(0),
            folded: self.folded.get(index).copied().unwrap_or(0),
            total_lines: self.total_lines.get(index).copied().unwrap_or(0),
            truncated: self.truncated.get(index).copied().unwrap_or(0),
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
        let base = self.at_index(index);
        let slope = self.ellipsis_slope.get(index).copied().unwrap_or(0);
        CurveEval {
            truncated: base.truncated.saturating_sub(slope.saturating_mul(delta)),
            ..base
        }
    }
}
