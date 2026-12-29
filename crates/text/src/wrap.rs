//! Fitting a line to a width: wrapping and truncation.

pub(crate) mod profile;

use anstyle::Style;

use crate::{
    cells::{BreakRole, prefix_len, text_width},
    text::{
        line::{Line, Piece},
        link::Link,
    },
};

/// The text an [`Overflow::Ellipsis`] cut ends with. One cell wide.
pub const ELLIPSIS: &str = "…";

/// What happens to a line wider than the width it is given.
///
/// Each variant is a policy a layout offers a column or a paragraph. No
/// policy splits a grapheme cluster.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum Overflow {
    /// Break lines at spaces and break-after separators (`|`). A segment wider
    /// than the width keeps a line of its own and runs past the width.
    #[default]
    KeepWords,
    /// Break lines at spaces and break-after separators (`|`), and break a
    /// segment wider than the width between clusters. A cluster wider than the
    /// width keeps a line of its own.
    Fold,
    /// Keep one line and cut it with an [`ELLIPSIS`] when it is too wide.
    Ellipsis,
}

impl Line {
    /// The width of the widest part of the line that `overflow` will not
    /// break: the minimum width it can be laid out in.
    pub(crate) fn minimum_width(&self, overflow: Overflow) -> u16 {
        let pieces = self.pieces();
        match overflow {
            Overflow::KeepWords => pieces
                .split(|piece| piece.role == BreakRole::Space)
                .flat_map(split_word_segments)
                .map(total_width)
                .max()
                .unwrap_or(0),
            Overflow::Fold => pieces
                .iter()
                .filter(|piece| piece.role != BreakRole::Space)
                .map(|piece| piece.width)
                .max()
                .unwrap_or(0),
            Overflow::Ellipsis => u16::from(self.width() > 0),
        }
    }

    /// The line cut to exactly `width` cells and ended with [`ELLIPSIS`], or
    /// the line itself when it fits.
    ///
    /// The text is cut at a cluster boundary. A wide cluster that straddles
    /// the cut is replaced by a space, so a cut line is never narrower than
    /// `width`. The padding and the ellipsis take the style and the link of
    /// the text they replace. A width of 0 gives an empty line.
    #[must_use]
    pub fn truncate(&self, width: u16) -> Self {
        if self.width() <= width {
            return self.clone();
        }
        let Some(budget) = width.checked_sub(ELLIPSIS_WIDTH) else {
            return Self::new();
        };
        let mut cut = Self::new();
        let mut used: u16 = 0;
        let mut style = Style::new();
        let mut link: Option<&Link> = None;
        for span in self.spans() {
            style = span.style();
            link = span.link();
            let span_width = span.width();
            if used.saturating_add(span_width) <= budget {
                cut.push(span.clone());
                used = used.saturating_add(span_width);
            } else {
                let room = budget.saturating_sub(used);
                let kept = span
                    .text()
                    .get(..prefix_len(span.text(), room))
                    .unwrap_or("");
                let gap = usize::from(room.saturating_sub(text_width(kept)));
                cut.append(kept, style, link);
                cut.append(&" ".repeat(gap), style, link);
                break;
            }
        }
        cut.append(ELLIPSIS, style, link);
        cut
    }

    /// The line fitted to `width` cells by `overflow`: wrapped into lines for
    /// [`Overflow::KeepWords`] and [`Overflow::Fold`], or cut into one line
    /// for [`Overflow::Ellipsis`].
    ///
    /// A wrapped line never ends in a space: the spaces at the end of the line
    /// and at each break are dropped. An ellipsis line that fits keeps the
    /// spaces it ends with, as [`Line::truncate`] does. Call
    /// [`trim_end`](Line::trim_end) first; [`Text`](crate::Text) does this for
    /// you. A width of 0 counts as 1 when wrapping.
    #[must_use]
    pub fn fit(&self, width: u16, overflow: Overflow) -> Vec<Self> {
        match overflow {
            Overflow::KeepWords | Overflow::Fold => self.wrap(width, overflow),
            Overflow::Ellipsis => vec![self.truncate(width)],
        }
    }

    /// The line broken into lines no wider than `width`, except where
    /// `overflow` lets a segment or a cluster run past it.
    fn wrap(&self, width: u16, overflow: Overflow) -> Vec<Self> {
        let pieces = self.pieces();
        let mut wrapper = Wrapper::new(width.max(1), overflow);
        for_each_word(&pieces, |space, word| wrapper.place(space, word));
        wrapper.finish()
    }
}

const ELLIPSIS_WIDTH: u16 = 1;

/// Splits a non-space word into atomic break segments, cutting immediately
/// after each [`BreakRole::After`] cluster so the separator stays attached to
/// the preceding segment.
pub(crate) fn split_word_segments<'a, 'b>(
    word: &'b [Piece<'a>],
) -> impl Iterator<Item = &'b [Piece<'a>]> {
    word.split_inclusive(|piece| piece.role == BreakRole::After)
}

/// Visits every `(preceding_space, word)` pair of `pieces` in order.
pub(crate) fn for_each_word<'a>(
    mut rest: &'a [Piece<'a>],
    mut visit: impl FnMut(&'a [Piece<'a>], &'a [Piece<'a>]),
) {
    while !rest.is_empty() {
        let space_len = rest
            .iter()
            .take_while(|piece| piece.role == BreakRole::Space)
            .count();
        let (space, tail) = rest.split_at(space_len);
        let word_len = tail
            .iter()
            .take_while(|piece| piece.role != BreakRole::Space)
            .count();
        let (word, next) = tail.split_at(word_len);
        if word.is_empty() {
            break;
        }
        visit(space, word);
        rest = next;
    }
}

pub(crate) fn total_width(pieces: &[Piece<'_>]) -> u16 {
    pieces
        .iter()
        .fold(0, |total, piece| total.saturating_add(piece.width))
}

fn first_segment_width(word: &[Piece<'_>]) -> u16 {
    split_word_segments(word).next().map_or(0, total_width)
}

/// The line being built and the lines already done.
///
/// A segment is placed after the spaces that came before it. Leading spaces
/// stay only on the first line, as indentation, and only when the first
/// segment still fits behind them. Every other space at a break is dropped, so
/// no line ends or starts with the spaces of a break.
struct Wrapper<'a> {
    width: u16,
    overflow: Overflow,
    lines: Vec<Line>,
    current: Vec<Piece<'a>>,
    current_width: u16,
}

impl<'a> Wrapper<'a> {
    fn new(width: u16, overflow: Overflow) -> Self {
        Self {
            width,
            overflow,
            lines: Vec::new(),
            current: Vec::new(),
            current_width: 0,
        }
    }

    fn place(&mut self, space: &[Piece<'a>], word: &[Piece<'a>]) {
        let space_width = total_width(space);
        let word_width = total_width(word);
        if self.current.is_empty() {
            let first_width = first_segment_width(word);
            let indented =
                self.lines.is_empty() && space_width.saturating_add(first_width) <= self.width;
            if indented {
                self.extend(space);
            }
            self.put_word(word, word_width);
        } else if self
            .current_width
            .saturating_add(space_width)
            .saturating_add(word_width)
            <= self.width
        {
            self.extend(space);
            self.extend(word);
        } else {
            self.break_line();
            self.put_word(word, word_width);
        }
    }

    /// Adds a word to the empty or fitting current line. When the whole word is
    /// wider than the remaining line width, breaks after [`BreakRole::After`]
    /// separators first, then folds oversized segments between clusters when
    /// `overflow` allows.
    fn put_word(&mut self, word: &[Piece<'a>], word_width: u16) {
        if self.current_width.saturating_add(word_width) <= self.width {
            self.extend(word);
            return;
        }
        for segment in split_word_segments(word) {
            let segment_width = total_width(segment);
            if !self.current.is_empty()
                && self.current_width.saturating_add(segment_width) > self.width
            {
                self.break_line();
            }
            self.put_segment(segment, segment_width);
        }
    }

    fn put_segment(&mut self, segment: &[Piece<'a>], segment_width: u16) {
        if self.overflow == Overflow::Fold && segment_width > self.width {
            for piece in segment {
                let overflows = self.current_width.saturating_add(piece.width) > self.width;
                if overflows && !self.current.is_empty() {
                    self.break_line();
                }
                self.push(*piece);
            }
        } else {
            self.extend(segment);
        }
    }

    fn extend(&mut self, pieces: &[Piece<'a>]) {
        for piece in pieces {
            self.push(*piece);
        }
    }

    fn push(&mut self, piece: Piece<'a>) {
        self.current_width = self.current_width.saturating_add(piece.width);
        self.current.push(piece);
    }

    fn break_line(&mut self) {
        self.lines.push(Line::from_pieces(&self.current));
        self.current.clear();
        self.current_width = 0;
    }

    fn finish(mut self) -> Vec<Line> {
        if !self.current.is_empty() || self.lines.is_empty() {
            self.break_line();
        }
        self.lines
    }
}
