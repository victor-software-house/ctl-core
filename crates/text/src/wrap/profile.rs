//! Allocation-free line-wrap and truncation height profiling.

use std::{
    num::{NonZeroU16, NonZeroU32},
    ops::Range,
};

use super::{Overflow, for_each_word, split_word_segments, total_width};
use crate::text::line::Line;

/// Result of evaluating a [`WrapProfile`] at one candidate column width.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WrapMetrics {
    /// Exact number of lines [`Text::render_as`](crate::Text::render_as)
    /// emits at the queried width.
    pub lines: u32,
    /// Total cells cut off across hard lines under [`Overflow::Ellipsis`], or
    /// `0` for wrapping policies.
    pub truncated_cells: u32,
    /// Number of hard lines strictly wider than the queried width under
    /// [`Overflow::Ellipsis`] (the slope of `truncated_cells`), or `0` for
    /// wrapping policies.
    pub truncated_lines: u32,
    /// Smallest width strictly greater than the queried width at which any
    /// line-break or truncation decision can change, or `None` when wider
    /// widths keep identical output.
    pub next_width: Option<u16>,
}

/// Compact, allocation-free wrapping profile for a [`Text`](crate::Text) value
/// under a fixed [`Context`](crate::Context) tab width and [`Overflow`] policy.
///
/// Built once per cell before a table width solver searches candidate column
/// widths. Evaluating [`metrics`](Self::metrics) at any candidate width runs
/// pure integer arithmetic over pre-measured word and segment widths with zero
/// heap allocations.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WrapProfile {
    mode: ProfileMode,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum ProfileMode {
    Empty,
    Ellipsis {
        line_widths: Vec<u16>,
    },
    Wrapped {
        policy: WrapPolicy,
        lines: Vec<Range<usize>>,
        words: Vec<WordMetrics>,
        segments: Vec<SegmentMetrics>,
        clusters: Vec<u16>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum WrapPolicy {
    KeepWords,
    Fold,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct WordMetrics {
    space: u16,
    width: u16,
    segment_start: usize,
    segment_len: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct SegmentMetrics {
    width: u16,
    cluster_start: usize,
    cluster_len: usize,
}

impl WrapProfile {
    /// Builds a profile from the trimmed hard lines of a [`Text`](crate::Text).
    pub(crate) fn from_lines(lines: &[Line], overflow: Overflow) -> Self {
        if lines.is_empty() {
            return Self {
                mode: ProfileMode::Empty,
            };
        }
        let mode = match overflow {
            Overflow::Ellipsis => ProfileMode::Ellipsis {
                line_widths: lines.iter().map(Line::width).collect(),
            },
            Overflow::KeepWords => build_wrapped(lines, WrapPolicy::KeepWords),
            Overflow::Fold => build_wrapped(lines, WrapPolicy::Fold),
        };
        Self { mode }
    }

    /// Evaluates the exact rendered line count, ellipsis truncation, and next
    /// width breakpoint at `width` cells without allocating.
    #[must_use]
    pub fn metrics(&self, width: u16) -> WrapMetrics {
        self.metrics_with_folds(width, None).0
    }

    /// Evaluates [`metrics`](Self::metrics) together with the exact count of
    /// visible mid-segment cluster fold breaks introduced at `width` cells
    /// without allocating.
    ///
    /// When `max_lines` is `Some(limit)`, only fold breaks whose continuation
    /// line falls within the first `limit` rendered lines across all hard
    /// lines are counted; [`WrapMetrics::lines`] still reports the uncapped
    /// wrapped line count. Returns `0` folds for [`Overflow::KeepWords`] and
    /// [`Overflow::Ellipsis`].
    #[must_use]
    pub fn metrics_with_folds(
        &self,
        width: u16,
        max_lines: Option<NonZeroU16>,
    ) -> (WrapMetrics, u32) {
        match &self.mode {
            ProfileMode::Empty => (
                WrapMetrics {
                    lines: 0,
                    truncated_cells: 0,
                    truncated_lines: 0,
                    next_width: None,
                },
                0,
            ),
            ProfileMode::Ellipsis { line_widths } => (eval_ellipsis(line_widths, width), 0),
            ProfileMode::Wrapped {
                policy,
                lines,
                words,
                segments,
                clusters,
            } => eval_wrapped(*policy, lines, words, segments, clusters, width, max_lines),
        }
    }
}

fn build_wrapped(hard_lines: &[Line], policy: WrapPolicy) -> ProfileMode {
    let mut lines = Vec::with_capacity(hard_lines.len());
    let mut words = Vec::new();
    let mut segments = Vec::new();
    let mut clusters = Vec::new();
    for line in hard_lines {
        let word_start = words.len();
        let pieces = line.pieces();
        for_each_word(&pieces, |space, word| {
            let segment_start = segments.len();
            for segment in split_word_segments(word) {
                let (cluster_start, cluster_len) = match policy {
                    WrapPolicy::KeepWords => (0, 0),
                    WrapPolicy::Fold => {
                        let offset = clusters.len();
                        clusters.extend(segment.iter().map(|piece| piece.width));
                        (offset, segment.len())
                    }
                };
                segments.push(SegmentMetrics {
                    width: total_width(segment),
                    cluster_start,
                    cluster_len,
                });
            }
            words.push(WordMetrics {
                space: total_width(space),
                width: total_width(word),
                segment_start,
                segment_len: segments.len().saturating_sub(segment_start),
            });
        });
        lines.push(word_start..words.len());
    }
    ProfileMode::Wrapped {
        policy,
        lines,
        words,
        segments,
        clusters,
    }
}

fn eval_ellipsis(line_widths: &[u16], width: u16) -> WrapMetrics {
    let mut truncated_cells: u32 = 0;
    let mut truncated_lines: u32 = 0;
    let mut next_width: Option<u16> = None;
    for &line_width in line_widths {
        if line_width > width {
            truncated_cells = truncated_cells.saturating_add(u32::from(line_width - width));
            truncated_lines = truncated_lines.saturating_add(1);
            next_width = Some(next_width.map_or(line_width, |best| best.min(line_width)));
        }
    }
    WrapMetrics {
        lines: u32::try_from(line_widths.len()).unwrap_or(u32::MAX),
        truncated_cells,
        truncated_lines,
        next_width,
    }
}

fn eval_wrapped(
    policy: WrapPolicy,
    lines: &[Range<usize>],
    words: &[WordMetrics],
    segments: &[SegmentMetrics],
    clusters: &[u16],
    width: u16,
    max_lines: Option<NonZeroU16>,
) -> (WrapMetrics, u32) {
    let target = width.max(1);
    let line_cap = max_lines.map(|limit| NonZeroU32::from(limit).get());
    let mut total_lines: u32 = 0;
    let mut total_folds: u32 = 0;
    let mut next_width: Option<u16> = None;
    for range in lines {
        let line_words = words.get(range.clone()).unwrap_or(&[]);
        let (count, folds, line_next) = eval_hard_line(
            policy,
            line_words,
            segments,
            clusters,
            target,
            total_lines,
            line_cap,
        );
        total_lines = total_lines.saturating_add(count);
        total_folds = total_folds.saturating_add(folds);
        if let Some(candidate) = line_next {
            next_width = Some(next_width.map_or(candidate, |best| best.min(candidate)));
        }
    }
    (
        WrapMetrics {
            lines: total_lines,
            truncated_cells: 0,
            truncated_lines: 0,
            next_width,
        },
        total_folds,
    )
}

fn record_next(best: &mut Option<u16>, needed: u32, width: u16) {
    if needed > u32::from(width)
        && let Ok(narrowed) = u16::try_from(needed)
    {
        *best = Some(best.map_or(narrowed, |current| current.min(narrowed)));
    }
}

/// Evaluates one trimmed hard line identically to [`Wrapper`](super::Wrapper),
/// returning `(line_count, visible_fold_breaks, next_break_change_width)`.
fn eval_hard_line(
    policy: WrapPolicy,
    words: &[WordMetrics],
    segments: &[SegmentMetrics],
    clusters: &[u16],
    width: u16,
    prior_lines: u32,
    line_cap: Option<u32>,
) -> (u32, u32, Option<u16>) {
    if words.is_empty() {
        return (1, 0, None);
    }
    let mut state = LineEvalState {
        width,
        policy,
        segments,
        clusters,
        prior_lines,
        line_cap,
        lines: 1,
        folds: 0,
        current_width: 0,
        current_empty: true,
        next_width: None,
    };
    for &word in words {
        state.place(word);
    }
    (state.lines, state.folds, state.next_width)
}

struct LineEvalState<'a> {
    width: u16,
    policy: WrapPolicy,
    segments: &'a [SegmentMetrics],
    clusters: &'a [u16],
    prior_lines: u32,
    line_cap: Option<u32>,
    lines: u32,
    folds: u32,
    current_width: u16,
    current_empty: bool,
    next_width: Option<u16>,
}

impl LineEvalState<'_> {
    fn place(&mut self, word: WordMetrics) {
        if self.current_empty {
            if self.lines == 1 && word.space > 0 {
                let first_width = self
                    .segments
                    .get(word.segment_start)
                    .map_or(word.width, |segment| segment.width);
                let needed = u32::from(word.space) + u32::from(first_width);
                if needed <= u32::from(self.width) {
                    self.current_width = word.space;
                    self.current_empty = false;
                } else {
                    record_next(&mut self.next_width, needed, self.width);
                }
            }
            self.put_word(word);
            return;
        }
        let combined =
            u32::from(self.current_width) + u32::from(word.space) + u32::from(word.width);
        if combined <= u32::from(self.width) {
            self.current_width = self
                .current_width
                .saturating_add(word.space)
                .saturating_add(word.width);
        } else {
            record_next(&mut self.next_width, combined, self.width);
            self.lines = self.lines.saturating_add(1);
            self.current_width = 0;
            self.current_empty = true;
            self.put_word(word);
        }
    }

    fn put_word(&mut self, word: WordMetrics) {
        let needed = u32::from(self.current_width) + u32::from(word.width);
        if needed <= u32::from(self.width) {
            self.current_width = self.current_width.saturating_add(word.width);
            self.current_empty = false;
            return;
        }
        record_next(&mut self.next_width, needed, self.width);
        let end = word.segment_start.saturating_add(word.segment_len);
        let slice = self.segments.get(word.segment_start..end).unwrap_or(&[]);
        for &segment in slice {
            if !self.current_empty {
                let combined = u32::from(self.current_width) + u32::from(segment.width);
                if combined > u32::from(self.width) {
                    record_next(&mut self.next_width, combined, self.width);
                    self.lines = self.lines.saturating_add(1);
                    self.current_width = 0;
                    self.current_empty = true;
                }
            }
            self.put_segment(segment);
        }
    }

    fn put_segment(&mut self, segment: SegmentMetrics) {
        match self.policy {
            WrapPolicy::Fold if segment.width > self.width => {
                record_next(&mut self.next_width, u32::from(segment.width), self.width);
                let end = segment.cluster_start.saturating_add(segment.cluster_len);
                let slice = self.clusters.get(segment.cluster_start..end).unwrap_or(&[]);
                for &cluster_width in slice {
                    let combined = u32::from(self.current_width) + u32::from(cluster_width);
                    if combined > u32::from(self.width) && !self.current_empty {
                        record_next(&mut self.next_width, combined, self.width);
                        self.lines = self.lines.saturating_add(1);
                        let emitted = self.prior_lines.saturating_add(self.lines);
                        if self.line_cap.is_none_or(|limit| emitted <= limit) {
                            self.folds = self.folds.saturating_add(1);
                        }
                        self.current_width = 0;
                    }
                    self.current_width = self.current_width.saturating_add(cluster_width);
                    self.current_empty = false;
                }
            }
            WrapPolicy::KeepWords | WrapPolicy::Fold => {
                self.current_width = self.current_width.saturating_add(segment.width);
                self.current_empty = false;
            }
        }
    }
}
