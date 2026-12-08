//! Choosing the width of each column of a table.

use std::cmp::Ordering;
use std::num::NonZeroU16;

/// How a [`Table`](crate::Table) distributes width across shrinkable columns
/// when its natural widths exceed the available width.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum WidthBalance {
    /// Narrow the widest columns first so short columns stay intact.
    ///
    /// When columns carry different [`Column::share`](crate::Column::share)
    /// weights, widths are balanced in proportion to each column's share via
    /// water-filling between each column's limit and natural width.
    #[default]
    WidestFirst,
    /// Distribute available width above column limits in proportion to each
    /// column's weighted shrinkable range `(natural - limit) * share`.
    Proportional,
}

/// What one column can be. `natural` is the width it takes with nothing
/// wrapped, `minimum` the narrowest it can be without breaking a word, and
/// `floor` the narrowest it can be at all, the widest cluster. `column_floor`
/// is the width no column goes below, whatever its overflow: see
/// [`column_floor`]. `share` is the column's relative weight when narrowing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Extent {
    pub(crate) natural: u16,
    pub(crate) minimum: u16,
    pub(crate) floor: u16,
    pub(crate) column_floor: u16,
    pub(crate) share: NonZeroU16,
}

impl Extent {
    /// The narrowest this column gets in a table with `framing`.
    ///
    /// It is the larger of the column floor and the limit the overflow sets:
    /// the widest word for an unframed table, the widest cluster for a framed
    /// one. Both passes of [`solve`], the narrowest width a table measures,
    /// and [`Table::fits`](crate::Table::fits) all read it, so one rule
    /// serves them.
    pub(crate) fn limit(self, framing: Framing) -> u16 {
        match framing {
            Framing::Framed => self.floor.max(self.column_floor),
            Framing::Unframed => self.minimum.max(self.column_floor),
        }
    }
}

/// The column floor of a column `natural` cells wide under a header `header`
/// cells wide, given the `setting`.
///
/// It is 0 when the setting is 0. Otherwise it is the larger of the header
/// width and the setting, and never more than the natural width, so a short
/// column is not padded.
pub(crate) fn column_floor(natural: u16, header: u16, setting: u16) -> u16 {
    if setting == 0 { 0 } else { natural.min(header.max(setting)) }
}

/// Whether the table has an outer frame that a wide word would break.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Framing {
    Framed,
    Unframed,
}

/// The content width of each column, given `available` cells for all of them.
///
/// 1. A column starts at its natural width.
/// 2. If the natural widths fit, they stay.
/// 3. Otherwise columns shrink according to `balance` and each column's share
///    without going below their limit, the larger of minimum and column floor.
/// 4. If those limits still do not fit, an unframed table stops, and its
///    columns run past the width at their limits. A framed table goes on to the
///    fold limits, the larger of the widest cluster and the column floor,
///    folding only the columns that can fold alone to make it fit. So a short
///    word beside a long URL stays whole.
///
/// These are the widths cells render at. The table then narrows each column
/// to its widest rendered line, step 6 of [`Table`](crate::Table).
pub(crate) fn solve(
    extents: &[Extent],
    available: u16,
    framing: Framing,
    balance: WidthBalance,
) -> Vec<u16> {
    let mut widths: Vec<u16> = extents.iter().map(|extent| extent.natural).collect();
    let shares: Vec<NonZeroU16> = extents.iter().map(|extent| extent.share).collect();
    let minimums: Vec<u16> = extents
        .iter()
        .map(|extent| extent.limit(Framing::Unframed))
        .collect();
    shrink(&mut widths, &minimums, &shares, available, balance);
    match framing {
        Framing::Framed => {
            let floors: Vec<u16> = extents
                .iter()
                .map(|extent| extent.limit(Framing::Framed))
                .collect();
            let limits = folding_limits(&widths, &floors, available);
            shrink(&mut widths, &limits, &shares, available, balance);
        }
        Framing::Unframed => {}
    }
    widths
}

/// The widths the fold pass shrinks `widths` to. A column that can fold to
/// its fold limit and make the table fit by itself has it, and the others
/// keep their width. When none can, every column has its fold limit.
fn folding_limits(widths: &[u16], floors: &[u16], available: u16) -> Vec<u16> {
    let missing = excess(widths, available);
    let alone = |width: u16, floor: u16| u64::from(width.saturating_sub(floor)) >= missing;
    if widths
        .iter()
        .zip(floors)
        .any(|(width, floor)| alone(*width, *floor))
    {
        widths
            .iter()
            .zip(floors)
            .map(
                |(width, floor)| {
                    if alone(*width, *floor) { *floor } else { *width }
                },
            )
            .collect()
    } else {
        floors.to_vec()
    }
}

/// How many cells `widths` take beyond `available`.
fn excess(widths: &[u16], available: u16) -> u64 {
    widths
        .iter()
        .fold(0_u64, |total, width| {
            total.saturating_add(u64::from(*width))
        })
        .saturating_sub(u64::from(available))
}

fn shrink(
    widths: &mut [u16],
    limits: &[u16],
    shares: &[NonZeroU16],
    available: u16,
    balance: WidthBalance,
) {
    if excess(widths, available) == 0 {
        return;
    }
    match balance {
        WidthBalance::WidestFirst if shares.iter().all(|share| share.get() == 1) => {
            shrink_unweighted(widths, limits, available);
        }
        WidthBalance::WidestFirst => {
            shrink_weighted_water_fill(widths, limits, shares, available);
        }
        WidthBalance::Proportional => {
            shrink_proportional(widths, limits, shares, available);
        }
    }
}

/// Takes cells from the widest columns until `widths` fit in `available` or
/// no column is above its limit.
///
/// The widest group is the columns tied at the widest width. It comes down to
/// the next width in one step: the next widest column's, or a member's limit.
/// When fewer cells are missing than that step takes, the group gives up the
/// same share each, and the rightmost members one more.
fn shrink_unweighted(widths: &mut [u16], limits: &[u16], available: u16) {
    let mut missing = excess(widths, available);
    while missing > 0 {
        let candidates: Vec<(usize, u16)> = widths
            .iter()
            .zip(limits)
            .enumerate()
            .filter(|(_, (width, limit))| width > limit)
            .map(|(index, (width, _))| (index, *width))
            .collect();
        let Some(widest) = candidates.iter().map(|(_, width)| *width).max() else {
            return;
        };
        let group: Vec<usize> = candidates
            .iter()
            .filter(|(_, width)| *width == widest)
            .map(|(index, _)| *index)
            .collect();
        let next = candidates
            .iter()
            .map(|(_, width)| *width)
            .filter(|width| *width < widest)
            .max()
            .unwrap_or(0);
        let stop = group
            .iter()
            .map(|index| limits[*index])
            .fold(next, u16::max);
        let members = u64::try_from(group.len()).unwrap_or(u64::MAX);
        let cells = u64::from(widest - stop).saturating_mul(members);
        if missing >= cells {
            for index in &group {
                widths[*index] = stop;
            }
            missing -= cells;
        } else {
            let each = u16::try_from(missing / members).unwrap_or(u16::MAX);
            let extra = usize::try_from(missing % members).unwrap_or(usize::MAX);
            for index in &group {
                widths[*index] -= each;
            }
            for index in group.iter().rev().take(extra) {
                widths[*index] -= 1;
            }
            return;
        }
    }
}

/// Total width required if every column is clamped to `min(width, limit)`.
fn min_width_sum(widths: &[u16], limits: &[u16]) -> u64 {
    limits
        .iter()
        .zip(widths.iter())
        .map(|(limit, width)| u64::from((*limit).min(*width)))
        .sum()
}

/// Pre-fixes every column already at or below its limit.
fn init_fixed(widths: &[u16], limits: &[u16]) -> Vec<Option<u16>> {
    widths
        .iter()
        .zip(limits.iter())
        .map(|(&width, &limit)| (width <= limit).then_some(width))
        .collect()
}

/// Sets every column to its limit when limits already exceed `available`,
/// returning `true` when done.
fn clamp_to_limits(widths: &mut [u16], limits: &[u16], available: u16) -> bool {
    if min_width_sum(widths, limits) < u64::from(available) {
        return false;
    }
    for (width, limit) in widths.iter_mut().zip(limits) {
        *width = (*width).min(*limit);
    }
    true
}

fn apply_assigned(widths: &mut [u16], fixed: Vec<Option<u16>>) {
    for (width, assigned) in widths.iter_mut().zip(fixed) {
        if let Some(value) = assigned {
            *width = value;
        }
    }
}

/// Evaluates `remaining * share_i / total_share` against `[limits[i],
/// widths[i]]` for every unfixed column and fixes whichever side clamping
/// forces. Returns `true` if any column was fixed (meaning another
/// water-filling pass is needed).
fn clamp_water_fill_pass(
    fixed: &mut [Option<u16>],
    widths: &[u16],
    limits: &[u16],
    shares: &[NonZeroU16],
    remaining: u64,
    total_share: u64,
) -> bool {
    let target_scaled = remaining.saturating_mul(total_share);
    let mut clamped_scaled: u64 = 0;
    let mut upper_hits = Vec::new();
    let mut lower_hits = Vec::new();
    for index in 0..widths.len() {
        if fixed[index].is_some() {
            continue;
        }
        let scaled = remaining.saturating_mul(u64::from(shares[index].get()));
        let high = u64::from(widths[index]).saturating_mul(total_share);
        let low = u64::from(limits[index]).saturating_mul(total_share);
        if scaled >= high {
            upper_hits.push(index);
            clamped_scaled = clamped_scaled.saturating_add(high);
        } else if scaled <= low {
            lower_hits.push(index);
            clamped_scaled = clamped_scaled.saturating_add(low);
        } else {
            clamped_scaled = clamped_scaled.saturating_add(scaled);
        }
    }
    if upper_hits.is_empty() && lower_hits.is_empty() {
        return false;
    }
    match clamped_scaled.cmp(&target_scaled) {
        Ordering::Less => {
            for index in upper_hits {
                fixed[index] = Some(widths[index]);
            }
        }
        Ordering::Greater => {
            for index in lower_hits {
                fixed[index] = Some(limits[index]);
            }
        }
        Ordering::Equal => {
            for index in upper_hits {
                fixed[index] = Some(widths[index]);
            }
            for index in lower_hits {
                fixed[index] = Some(limits[index]);
            }
        }
    }
    true
}

/// Weighted water-filling: finds `w_i = clamp(lambda * share_i, limits[i],
/// widths[i])` whose sum equals `available` (or sets every column to its limit
/// when limits already exceed `available`).
fn shrink_weighted_water_fill(
    widths: &mut [u16],
    limits: &[u16],
    shares: &[NonZeroU16],
    available: u16,
) {
    if clamp_to_limits(widths, limits, available) {
        return;
    }

    let len = widths.len();
    let mut fixed = init_fixed(widths, limits);
    let target = u64::from(available);

    loop {
        let fixed_sum: u64 = fixed.iter().filter_map(|value| *value).map(u64::from).sum();
        let remaining = target.saturating_sub(fixed_sum);
        let total_share: u64 = fixed
            .iter()
            .enumerate()
            .filter(|(_, value)| value.is_none())
            .map(|(index, _)| u64::from(shares[index].get()))
            .sum();
        if total_share == 0 {
            break;
        }
        if clamp_water_fill_pass(&mut fixed, widths, limits, shares, remaining, total_share) {
            continue;
        }

        let mut distributed: u64 = 0;
        let mut remainders: Vec<(usize, u64)> = Vec::new();
        for index in 0..len {
            if fixed[index].is_some() {
                continue;
            }
            let scaled = remaining.saturating_mul(u64::from(shares[index].get()));
            let floor_val = u16::try_from(scaled / total_share).unwrap_or(u16::MAX);
            fixed[index] = Some(floor_val);
            distributed = distributed.saturating_add(u64::from(floor_val));
            remainders.push((index, scaled % total_share));
        }
        distribute_remainders(
            &mut fixed,
            widths,
            &mut remainders,
            remaining.saturating_sub(distributed),
        );
        break;
    }

    apply_assigned(widths, fixed);
}

/// Distributes available width above column limits in proportion to each
/// column's weighted flexible range `(widths[i] - limits[i]) * shares[i]`.
fn shrink_proportional(widths: &mut [u16], limits: &[u16], shares: &[NonZeroU16], available: u16) {
    if clamp_to_limits(widths, limits, available) {
        return;
    }

    let min_sum = min_width_sum(widths, limits);
    let len = widths.len();
    let mut fixed = init_fixed(widths, limits);
    let mut remaining_slack = u64::from(available).saturating_sub(min_sum);

    loop {
        let total_weight: u64 = (0..len)
            .filter(|index| fixed[*index].is_none())
            .map(|index| {
                u64::from(widths[index] - limits[index])
                    .saturating_mul(u64::from(shares[index].get()))
            })
            .sum();
        if total_weight == 0 {
            break;
        }

        let mut capped = false;
        for index in 0..len {
            if fixed[index].is_some() {
                continue;
            }
            let cap = u64::from(widths[index] - limits[index]);
            let weight = cap.saturating_mul(u64::from(shares[index].get()));
            if remaining_slack.saturating_mul(weight) >= cap.saturating_mul(total_weight) {
                fixed[index] = Some(widths[index]);
                remaining_slack = remaining_slack.saturating_sub(cap);
                capped = true;
            }
        }
        if capped {
            continue;
        }

        let mut distributed: u64 = 0;
        let mut remainders: Vec<(usize, u64)> = Vec::new();
        for index in 0..len {
            if fixed[index].is_some() {
                continue;
            }
            let cap = u64::from(widths[index] - limits[index]);
            let weight = cap.saturating_mul(u64::from(shares[index].get()));
            let scaled = remaining_slack.saturating_mul(weight);
            let gain = u16::try_from(scaled / total_weight).unwrap_or(u16::MAX);
            fixed[index] = Some(limits[index].saturating_add(gain));
            distributed = distributed.saturating_add(u64::from(gain));
            remainders.push((index, scaled % total_weight));
        }
        distribute_remainders(
            &mut fixed,
            widths,
            &mut remainders,
            remaining_slack.saturating_sub(distributed),
        );
        break;
    }

    apply_assigned(widths, fixed);
}

fn distribute_remainders(
    fixed: &mut [Option<u16>],
    upper: &[u16],
    remainders: &mut Vec<(usize, u64)>,
    mut leftover: u64,
) {
    while leftover > 0 {
        let best = remainders
            .iter()
            .enumerate()
            .filter(|(_, (index, _))| fixed[*index].is_some_and(|slot| slot < upper[*index]))
            .max_by(|(_, (idx_a, rem_a)), (_, (idx_b, rem_b))| {
                rem_a.cmp(rem_b).then_with(|| idx_b.cmp(idx_a))
            })
            .map(|(pos, &(index, _))| (pos, index));
        let Some((pos, index)) = best else {
            break;
        };
        if let Some(slot) = fixed[index].as_mut() {
            *slot += 1;
        }
        remainders.swap_remove(pos);
        leftover -= 1;
    }
}

#[cfg(test)]
mod tests;
