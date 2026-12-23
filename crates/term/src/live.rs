//! Cursor-managed live redraw regions built on [`Encoder`].
//!
//! `ctl-term` stays the sole emitter of escape sequences in the workspace:
//! callers render [`Line`]s through `ctl-layout` and hand them here to redraw
//! in place, clear, or commit permanently.

use std::io::{self, Write};
use std::slice;

use ctl_text::{Line, prefix_len, text_width};

use crate::encode::Encoder;
use crate::encode::hyperlink::Hyperlinks;
use crate::terminal::Terminal;

/// DECTCEM sequence that hides the terminal cursor during live redraws.
const HIDE_CURSOR: &str = "\u{1b}[?25l";

/// DECTCEM sequence that restores the terminal cursor after live redraws.
const SHOW_CURSOR: &str = "\u{1b}[?25h";

/// CSI sequence that clears from the cursor to the end of the screen.
const CLEAR_TO_END: &str = "\u{1b}[J";

/// DEC private mode 2026 sequence beginning a synchronised atomic terminal
/// update so supporting terminals paint the entire redraw on one frame.
const SYNC_BEGIN: &str = "\u{1b}[?2026h";

/// DEC private mode 2026 sequence ending a synchronised atomic terminal update.
const SYNC_END: &str = "\u{1b}[?2026l";

/// DECSET 2004 sequence enabling bracketed paste mode.
const PASTE_ENABLE: &str = "\u{1b}[?2004h";

/// DECRST 2004 sequence disabling bracketed paste mode.
const PASTE_DISABLE: &str = "\u{1b}[?2004l";

/// RAII guard that enables bracketed paste (`DECSET 2004`) on standard error
/// and unconditionally disables it and restores the terminal cursor
/// (`DECTCEM`) on drop, including during stack unwinding.
#[derive(Debug)]
pub struct TerminalGuard {
    active: bool,
}

impl TerminalGuard {
    /// Enable bracketed paste mode on standard error and return a guard that
    /// restores bracketed paste and cursor visibility if dropped without
    /// [`Self::disarm`].
    ///
    /// # Errors
    ///
    /// Returns any I/O error raised while writing or flushing standard error.
    pub fn enter_stderr() -> io::Result<Self> {
        let mut stderr = io::stderr();
        stderr.write_all(PASTE_ENABLE.as_bytes())?;
        stderr.flush()?;
        Ok(Self { active: true })
    }

    /// Disable bracketed paste mode cleanly after normal prompt completion
    /// without emitting an extra cursor-show sequence.
    ///
    /// # Errors
    ///
    /// Returns any I/O error raised while writing or flushing standard error.
    pub fn disarm(mut self) -> io::Result<()> {
        self.active = false;
        let mut stderr = io::stderr();
        stderr.write_all(PASTE_DISABLE.as_bytes())?;
        stderr.flush()
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        if self.active {
            let mut stderr = io::stderr();
            let _ = stderr.write_all(PASTE_DISABLE.as_bytes());
            let _ = stderr.write_all(SHOW_CURSOR.as_bytes());
            let _ = stderr.flush();
        }
    }
}

/// How a [`LiveRegion`] writes successive frames.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum RedrawMode {
    /// Rewind the previous frame with cursor-up and clear-to-end sequences
    /// before writing the next frame.
    InPlace,
    /// Write each frame sequentially without cursor-control escape sequences.
    Append,
}

/// Zero-based `(line, column)` target inside a live frame where the native
/// terminal cursor should be parked after redrawing.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct CursorPosition {
    /// Zero-based index into the `lines` slice passed to
    /// [`LiveRegion::redraw_with_cursor`].
    pub line: usize,
    /// Zero-based display-column offset within that logical line.
    pub column: u16,
}

impl CursorPosition {
    /// Create a cursor position at logical `line` and display `column`.
    #[must_use]
    pub const fn new(line: usize, column: u16) -> Self {
        Self { line, column }
    }
}

/// Manages an active terminal region that redraws [`Line`] frames through
/// [`Encoder`].
///
/// In [`RedrawMode::InPlace`], [`LiveRegion::redraw`] wraps each redraw in
/// DEC 2026 synchronised output (`\x1b[?2026h` ... `\x1b[?2026l`), skips
/// identical frames, diffs unchanged leading lines, rewinds over changed
/// physical rows, clears trailing cells, and writes only the changed suffix.
/// [`LiveRegion::redraw_with_cursor`] also supports parking the terminal's
/// native cursor at a [`CursorPosition`] inside the active frame (moving only
/// the cursor when the frame text is unchanged). [`LiveRegion::commit`]
/// replaces the active frame with permanent lines and restores the cursor. In
/// [`RedrawMode::Append`], no cursor-control escape sequences are written.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LiveRegion {
    encoder: Encoder,
    mode: RedrawMode,
    columns: Option<u16>,
    drawn_lines: usize,
    cursor_row: usize,
    cursor_hidden: bool,
    last_lines: Vec<Line>,
    last_encoded: Vec<String>,
    last_row_counts: Vec<usize>,
    last_cursor: Option<CursorPosition>,
    reflowed: bool,
}

impl LiveRegion {
    const fn with_mode(encoder: Encoder, mode: RedrawMode) -> Self {
        Self {
            encoder,
            mode,
            columns: None,
            drawn_lines: 0,
            cursor_row: 0,
            cursor_hidden: false,
            last_lines: Vec::new(),
            last_encoded: Vec::new(),
            last_row_counts: Vec::new(),
            last_cursor: None,
            reflowed: false,
        }
    }

    /// Start an in-place live region backed by `encoder`.
    #[must_use]
    pub const fn new(encoder: Encoder) -> Self {
        Self::with_mode(encoder, RedrawMode::InPlace)
    }

    /// Start an append-only region backed by `encoder` that never emits cursor
    /// movement or cursor visibility escape sequences.
    #[must_use]
    pub const fn append(encoder: Encoder) -> Self {
        Self::with_mode(encoder, RedrawMode::Append)
    }

    /// Start a live region matching `terminal`'s colour depth, hyperlink
    /// policy, width, and attachment state: [`RedrawMode::InPlace`] when
    /// attached to a terminal and [`RedrawMode::Append`] otherwise.
    #[must_use]
    pub fn for_terminal(terminal: Terminal) -> Self {
        let encoder =
            Encoder::new(terminal.color()).hyperlinks(Hyperlinks::from(terminal.hyperlinks()));
        let mut region =
            if terminal.is_attached() { Self::new(encoder) } else { Self::append(encoder) };
        region.columns = terminal.physical_width;
        region
    }

    /// Set the physical terminal column width used to count wrapped rows when
    /// rewinding an in-place frame. Passing `0` clears the width bound.
    #[must_use]
    pub fn with_columns(mut self, columns: u16) -> Self {
        self.columns = (columns > 0).then_some(columns);
        self
    }

    /// Update the physical terminal column width used to count wrapped rows.
    ///
    /// Passing `Some(0)` or `None` clears the width bound. When the width
    /// changes while a live frame is on screen, cached row and cursor offsets
    /// are recomputed for the reflowed lines and the next redraw repaints the
    /// whole frame rather than diffing against pre-resize rows.
    pub fn set_columns(&mut self, columns: Option<u16>) {
        let next = columns.filter(|&width| width > 0);
        if self.columns == next {
            return;
        }
        self.columns = next;
        if self.drawn_lines > 0 {
            self.reflowed = true;
            let row_counts: Vec<usize> = self
                .last_lines
                .iter()
                .map(|line| physical_rows(line, self.columns))
                .collect();
            let total: usize = row_counts.iter().copied().sum();
            self.drawn_lines = total;
            self.cursor_row = self.last_cursor.map_or(total, |pos| {
                physical_cursor(&self.last_lines, pos, self.columns).0
            });
            self.last_row_counts = row_counts;
        }
    }

    /// The physical terminal column width used for wrapped-row accounting.
    #[must_use]
    pub const fn columns(&self) -> Option<u16> {
        self.columns
    }

    /// The redraw mode of this region.
    #[must_use]
    pub const fn mode(&self) -> RedrawMode {
        self.mode
    }

    /// The number of physical terminal rows currently held in the active redraw
    /// frame.
    #[must_use]
    pub const fn drawn_lines(&self) -> usize {
        self.drawn_lines
    }

    /// Whether this region has hidden the terminal cursor and not yet restored
    /// it.
    #[must_use]
    pub const fn is_cursor_hidden(&self) -> bool {
        self.cursor_hidden
    }

    /// Hide the terminal cursor when redrawing in place.
    ///
    /// # Errors
    ///
    /// Returns any I/O error raised while writing or flushing `writer`.
    pub fn hide_cursor<W: Write>(&mut self, writer: &mut W) -> io::Result<()> {
        if self.mode == RedrawMode::InPlace && !self.cursor_hidden {
            writer.write_all(HIDE_CURSOR.as_bytes())?;
            writer.flush()?;
            self.cursor_hidden = true;
        }
        Ok(())
    }

    /// Restore the terminal cursor if this region hid it.
    ///
    /// # Errors
    ///
    /// Returns any I/O error raised while writing or flushing `writer`.
    pub fn show_cursor<W: Write>(&mut self, writer: &mut W) -> io::Result<()> {
        if self.cursor_hidden {
            writer.write_all(SHOW_CURSOR.as_bytes())?;
            writer.flush()?;
            self.cursor_hidden = false;
        }
        Ok(())
    }

    /// Write permanent lines directly without cursor rewinding or hiding.
    ///
    /// Any active frame should be cleared or committed before calling this
    /// method so permanent output stays ordered cleanly.
    ///
    /// # Errors
    ///
    /// Returns any I/O error raised while writing or flushing `writer`.
    pub fn write_static<W: Write>(&self, writer: &mut W, lines: &[Line]) -> io::Result<()> {
        let encoded = self.encoder.encode(lines);
        writer.write_all(encoded.as_bytes())?;
        writer.flush()
    }

    /// Replace the active frame with `lines`, hiding the terminal cursor while
    /// the frame stays active in [`RedrawMode::InPlace`].
    ///
    /// # Errors
    ///
    /// Returns any I/O error raised while writing or flushing `writer`.
    pub fn redraw<W: Write>(&mut self, writer: &mut W, lines: &[Line]) -> io::Result<()> {
        self.redraw_with_cursor(writer, lines, None)
    }

    /// Replace the active frame with `lines` and optionally park the terminal's
    /// native cursor at `cursor` in [`RedrawMode::InPlace`].
    ///
    /// When `cursor` is `Some(pos)` and `pos.line < lines.len()`, the cursor is
    /// kept hidden while rewinding and painting the frame to avoid flicker,
    /// then moved to `(pos.line, pos.column)` (accounting for wrapped wide
    /// glyphs) and made visible. When the frame text is unchanged, only cursor
    /// movement is emitted; when both text and cursor are unchanged, nothing is
    /// written. In [`RedrawMode::Append`], `cursor` is ignored and no escape
    /// sequences are emitted.
    ///
    /// # Errors
    ///
    /// Returns any I/O error raised while writing or flushing `writer`.
    pub fn redraw_with_cursor<W: Write>(
        &mut self,
        writer: &mut W,
        lines: &[Line],
        cursor: Option<CursorPosition>,
    ) -> io::Result<()> {
        if self.mode == RedrawMode::Append {
            let encoded = self.encoder.encode(lines);
            writer.write_all(encoded.as_bytes())?;
            writer.flush()?;
            self.reset_active_state();
            return Ok(());
        }

        let encoded_lines: Vec<String> = lines
            .iter()
            .map(|line| self.encoder.encode(slice::from_ref(line)))
            .collect();
        let row_counts: Vec<usize> = lines
            .iter()
            .map(|line| physical_rows(line, self.columns))
            .collect();
        let total_rows: usize = row_counts.iter().copied().sum();
        let effective_cursor = cursor.filter(|pos| pos.line < lines.len());

        if self.drawn_lines > 0 && !self.reflowed && encoded_lines == self.last_encoded {
            if effective_cursor == self.last_cursor {
                return Ok(());
            }
            return self.move_cursor_only(writer, lines, total_rows, effective_cursor);
        }

        let first_diff = if self.drawn_lines == 0 || self.reflowed {
            0
        } else {
            self.last_encoded
                .iter()
                .zip(&encoded_lines)
                .zip(self.last_row_counts.iter().zip(&row_counts))
                .take_while(|((prev, next), (prev_rows, next_rows))| {
                    prev == next && prev_rows == next_rows
                })
                .count()
        };
        let unchanged_rows: usize = row_counts.iter().take(first_diff).copied().sum();

        let mut out = String::new();
        out.push_str(SYNC_BEGIN);
        if !self.cursor_hidden {
            out.push_str(HIDE_CURSOR);
            self.cursor_hidden = true;
        }
        if self.drawn_lines > 0 {
            push_vertical_move(&mut out, self.cursor_row, unchanged_rows);
            out.push_str(CLEAR_TO_END);
        }
        for encoded in encoded_lines.iter().skip(first_diff) {
            out.push_str(encoded);
        }

        let (next_cursor_row, next_cursor_hidden) =
            effective_cursor.map_or((total_rows, true), |pos| {
                let (target_row, target_col) = physical_cursor(lines, pos, self.columns);
                push_park_cursor(&mut out, total_rows, target_row, target_col);
                out.push_str(SHOW_CURSOR);
                (target_row, false)
            });
        out.push_str(SYNC_END);

        writer.write_all(out.as_bytes())?;
        writer.flush()?;
        self.drawn_lines = total_rows;
        self.cursor_row = next_cursor_row;
        self.cursor_hidden = next_cursor_hidden;
        self.last_lines = lines.to_vec();
        self.last_encoded = encoded_lines;
        self.last_row_counts = row_counts;
        self.last_cursor = effective_cursor;
        self.reflowed = false;
        Ok(())
    }

    fn move_cursor_only<W: Write>(
        &mut self,
        writer: &mut W,
        lines: &[Line],
        total_rows: usize,
        effective_cursor: Option<CursorPosition>,
    ) -> io::Result<()> {
        let mut out = String::new();
        out.push_str(SYNC_BEGIN);
        let (next_cursor_row, next_cursor_hidden) = match effective_cursor {
            None => {
                if !self.cursor_hidden {
                    out.push_str(HIDE_CURSOR);
                }
                push_vertical_move(&mut out, self.cursor_row, total_rows);
                (total_rows, true)
            }
            Some(pos) => {
                let (target_row, target_col) = physical_cursor(lines, pos, self.columns);
                push_vertical_move(&mut out, self.cursor_row, target_row);
                if target_col > 0 {
                    out.push_str("\u{1b}[");
                    out.push_str(&target_col.to_string());
                    out.push('C');
                }
                if self.cursor_hidden {
                    out.push_str(SHOW_CURSOR);
                }
                (target_row, false)
            }
        };
        out.push_str(SYNC_END);

        writer.write_all(out.as_bytes())?;
        writer.flush()?;
        self.cursor_row = next_cursor_row;
        self.cursor_hidden = next_cursor_hidden;
        self.last_cursor = effective_cursor;
        Ok(())
    }

    /// Erase the active frame without writing replacement lines.
    ///
    /// # Errors
    ///
    /// Returns any I/O error raised while writing or flushing `writer`.
    pub fn clear<W: Write>(&mut self, writer: &mut W) -> io::Result<()> {
        if self.mode != RedrawMode::InPlace || self.drawn_lines == 0 {
            return Ok(());
        }
        let mut out = String::new();
        out.push_str(SYNC_BEGIN);
        self.push_rewind(&mut out);
        out.push_str(SYNC_END);
        writer.write_all(out.as_bytes())?;
        writer.flush()?;
        self.reset_active_state();
        Ok(())
    }

    /// Replace the active frame with permanent final `lines`, reset the active
    /// line count to zero, and restore cursor visibility.
    ///
    /// # Errors
    ///
    /// Returns any I/O error raised while writing or flushing `writer`.
    pub fn commit<W: Write>(&mut self, writer: &mut W, lines: &[Line]) -> io::Result<()> {
        let mut out = String::new();
        if self.mode == RedrawMode::InPlace {
            out.push_str(SYNC_BEGIN);
            self.push_rewind(&mut out);
        }
        out.push_str(&self.encoder.encode(lines));
        if self.cursor_hidden {
            out.push_str(SHOW_CURSOR);
        }
        if self.mode == RedrawMode::InPlace {
            out.push_str(SYNC_END);
        }
        writer.write_all(out.as_bytes())?;
        writer.flush()?;
        self.cursor_hidden = false;
        self.reset_active_state();
        Ok(())
    }

    /// Finish the live region by advancing past any active frame, restoring the
    /// cursor if hidden, and resetting the active frame line count.
    ///
    /// # Errors
    ///
    /// Returns any I/O error raised while writing or flushing `writer`.
    pub fn finish<W: Write>(&mut self, writer: &mut W) -> io::Result<()> {
        if self.mode == RedrawMode::InPlace && self.drawn_lines > self.cursor_row {
            let down = self.drawn_lines.saturating_sub(self.cursor_row);
            let mut out = String::new();
            out.push_str("\u{1b}[");
            out.push_str(&down.to_string());
            out.push_str("B\r");
            if self.cursor_hidden {
                out.push_str(SHOW_CURSOR);
                self.cursor_hidden = false;
            }
            writer.write_all(out.as_bytes())?;
            writer.flush()?;
        }
        self.reset_active_state();
        self.show_cursor(writer)
    }

    fn reset_active_state(&mut self) {
        self.drawn_lines = 0;
        self.cursor_row = 0;
        self.last_lines.clear();
        self.last_encoded.clear();
        self.last_row_counts.clear();
        self.last_cursor = None;
        self.reflowed = false;
    }

    fn push_rewind(&self, out: &mut String) {
        if self.drawn_lines > 0 {
            push_vertical_move(out, self.cursor_row, 0);
            out.push_str(CLEAR_TO_END);
        }
    }
}

fn push_vertical_move(out: &mut String, from_row: usize, to_row: usize) {
    out.push('\r');
    if from_row > to_row {
        let up = from_row.saturating_sub(to_row);
        out.push_str("\u{1b}[");
        out.push_str(&up.to_string());
        out.push('A');
    } else if to_row > from_row {
        let down = to_row.saturating_sub(from_row);
        out.push_str("\u{1b}[");
        out.push_str(&down.to_string());
        out.push('B');
    }
}

fn push_park_cursor(out: &mut String, total_rows: usize, target_row: usize, target_col: u16) {
    let up = total_rows.saturating_sub(target_row);
    if up > 0 {
        out.push_str("\u{1b}[");
        out.push_str(&up.to_string());
        out.push('A');
    }
    out.push('\r');
    if target_col > 0 {
        out.push_str("\u{1b}[");
        out.push_str(&target_col.to_string());
        out.push('C');
    }
}

/// Physical `(row, column)` coordinates within `lines` for a logical cursor
/// position, accounting for terminal soft wrapping of wide glyphs at `columns`.
fn physical_cursor(lines: &[Line], pos: CursorPosition, columns: Option<u16>) -> (usize, u16) {
    let base_row: usize = lines
        .iter()
        .take(pos.line)
        .map(|line| physical_rows(line, columns))
        .sum();
    let Some(cols) = columns.filter(|&width| width > 0) else {
        return (base_row, pos.column);
    };
    let Some(line) = lines.get(pos.line) else {
        return (base_row, pos.column.min(cols.saturating_sub(1)));
    };

    let max_offset = physical_rows(line, Some(cols)).saturating_sub(1);
    let mut row = 0usize;
    let mut col = 0u16;
    let mut remaining = pos.column;

    for span in line.spans() {
        let mut rest = span.text();
        while !rest.is_empty() && remaining > 0 {
            let rem = cols.saturating_sub(col);
            let budget = rem.min(remaining);
            let fit = prefix_len(rest, budget);
            if fit > 0
                && let Some((head, tail)) = rest.split_at_checked(fit)
            {
                let consumed = text_width(head);
                col = col.saturating_add(consumed);
                remaining = remaining.saturating_sub(consumed);
                rest = tail;
            } else if col > 0 && prefix_len(rest, rem) == 0 {
                row = row.saturating_add(1);
                col = 0;
            } else if col == 0 && remaining >= cols {
                let mut chars = rest.chars();
                let _ = chars.next();
                rest = chars.as_str();
                remaining = remaining.saturating_sub(cols);
                row = row.saturating_add(1);
            } else {
                break;
            }
        }
    }

    if remaining > 0 {
        let extra = col.saturating_add(remaining);
        row = row.saturating_add(usize::from(extra.checked_div(cols).unwrap_or(0)));
        col = extra.checked_rem(cols).unwrap_or(0);
    }

    if col >= cols {
        if row < max_offset {
            row = row.saturating_add(1);
            col = 0;
        } else {
            col = cols.saturating_sub(1);
        }
    }

    if row > max_offset {
        (base_row.saturating_add(max_offset), cols.saturating_sub(1))
    } else {
        (base_row.saturating_add(row), col)
    }
}

/// Physical terminal rows occupied by `line` inside a terminal of `columns`
/// width, matching how terminals move a 2-column glyph whole to the next row
/// when only one cell remains on the current row.
fn physical_rows(line: &Line, columns: Option<u16>) -> usize {
    let Some(cols) = columns.filter(|&width| width > 0) else {
        return 1;
    };
    let mut row = 0usize;
    let mut col = 0u16;
    for span in line.spans() {
        let mut rest = span.text();
        while !rest.is_empty() {
            let rem = cols.saturating_sub(col);
            let fit = prefix_len(rest, rem);
            if fit > 0
                && let Some((head, tail)) = rest.split_at_checked(fit)
            {
                col = col.saturating_add(text_width(head));
                rest = tail;
                if !rest.is_empty() {
                    row = row.saturating_add(1);
                    col = 0;
                }
            } else if col > 0 {
                row = row.saturating_add(1);
                col = 0;
            } else {
                let mut chars = rest.chars();
                let _ = chars.next();
                rest = chars.as_str();
                col = cols;
            }
        }
    }
    row.saturating_add(1)
}
