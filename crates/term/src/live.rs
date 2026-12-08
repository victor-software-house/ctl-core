//! Cursor-managed live redraw regions built on [`Encoder`].
//!
//! `ctl-term` stays the sole emitter of escape sequences in the workspace:
//! callers render [`Line`]s through `ctl-layout` and hand them here to redraw
//! in place, clear, or commit permanently.

use std::io::{self, Write};

use ctl_text::Line;

use crate::encode::Encoder;
use crate::encode::hyperlink::Hyperlinks;
use crate::terminal::Terminal;

/// DECTCEM sequence that hides the terminal cursor during live redraws.
const HIDE_CURSOR: &str = "\u{1b}[?25l";

/// DECTCEM sequence that restores the terminal cursor after live redraws.
const SHOW_CURSOR: &str = "\u{1b}[?25h";

/// CSI sequence that clears from the cursor to the end of the screen.
const CLEAR_TO_END: &str = "\u{1b}[J";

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
/// In [`RedrawMode::InPlace`], [`LiveRegion::redraw`] hides the cursor on the
/// first frame, rewinds over previously drawn physical rows, clears trailing
/// cells, and writes the new frame. [`LiveRegion::redraw_with_cursor`] also
/// supports parking the terminal's native cursor at a [`CursorPosition`] inside
/// the active frame (for example on a text input row) while keeping it hidden
/// during redraws to avoid flicker. [`LiveRegion::commit`] replaces the active
/// frame with permanent lines and restores the cursor. In
/// [`RedrawMode::Append`], no cursor-control escape sequences are written.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LiveRegion {
    encoder: Encoder,
    mode: RedrawMode,
    columns: Option<u16>,
    drawn_lines: usize,
    cursor_row: usize,
    cursor_hidden: bool,
}

impl LiveRegion {
    /// Start an in-place live region backed by `encoder`.
    #[must_use]
    pub const fn new(encoder: Encoder) -> Self {
        Self {
            encoder,
            mode: RedrawMode::InPlace,
            columns: None,
            drawn_lines: 0,
            cursor_row: 0,
            cursor_hidden: false,
        }
    }

    /// Start an append-only region backed by `encoder` that never emits cursor
    /// movement or cursor visibility escape sequences.
    #[must_use]
    pub const fn append(encoder: Encoder) -> Self {
        Self {
            encoder,
            mode: RedrawMode::Append,
            columns: None,
            drawn_lines: 0,
            cursor_row: 0,
            cursor_hidden: false,
        }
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
    /// then moved to `(pos.line, pos.column)` (accounting for wrapped rows) and
    /// made visible. In [`RedrawMode::Append`], `cursor` is ignored and no
    /// escape sequences are emitted.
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
            self.drawn_lines = 0;
            self.cursor_row = 0;
            return Ok(());
        }

        let mut out = String::new();
        if !self.cursor_hidden {
            out.push_str(HIDE_CURSOR);
            self.cursor_hidden = true;
        }
        self.push_rewind(&mut out);
        out.push_str(&self.encoder.encode(lines));

        let total_rows: usize = lines
            .iter()
            .map(|line| physical_rows(line.width(), self.columns))
            .sum();

        let (next_cursor_row, next_cursor_hidden) = cursor
            .filter(|pos| pos.line < lines.len())
            .map_or((total_rows, true), |pos| {
                let (target_row, target_col) = physical_cursor(lines, pos, self.columns);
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
                out.push_str(SHOW_CURSOR);
                (target_row, false)
            });

        writer.write_all(out.as_bytes())?;
        writer.flush()?;
        self.drawn_lines = total_rows;
        self.cursor_row = next_cursor_row;
        self.cursor_hidden = next_cursor_hidden;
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
        self.push_rewind(&mut out);
        writer.write_all(out.as_bytes())?;
        writer.flush()?;
        self.drawn_lines = 0;
        self.cursor_row = 0;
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
            self.push_rewind(&mut out);
        }
        out.push_str(&self.encoder.encode(lines));
        if self.cursor_hidden {
            out.push_str(SHOW_CURSOR);
        }
        writer.write_all(out.as_bytes())?;
        writer.flush()?;
        self.cursor_hidden = false;
        self.drawn_lines = 0;
        self.cursor_row = 0;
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
            let down = self.drawn_lines - self.cursor_row;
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
        self.drawn_lines = 0;
        self.cursor_row = 0;
        self.show_cursor(writer)
    }

    fn push_rewind(&self, out: &mut String) {
        if self.drawn_lines > 0 {
            out.push('\r');
            if self.cursor_row > 0 {
                out.push_str("\u{1b}[");
                out.push_str(&self.cursor_row.to_string());
                out.push('A');
            }
            out.push_str(CLEAR_TO_END);
        }
    }
}

/// Physical `(row, column)` coordinates within `lines` for a logical cursor
/// position, accounting for soft wrapping at `columns`.
fn physical_cursor(lines: &[Line], pos: CursorPosition, columns: Option<u16>) -> (usize, u16) {
    let base_row: usize = lines
        .iter()
        .take(pos.line)
        .map(|line| physical_rows(line.width(), columns))
        .sum();
    let Some(cols) = columns.filter(|&width| width > 0) else {
        return (base_row, pos.column);
    };
    let line_width = lines.get(pos.line).map_or(0, Line::width);
    let max_offset = physical_rows(line_width, Some(cols)).saturating_sub(1);
    let raw_offset = usize::from(pos.column / cols);
    if raw_offset > max_offset {
        (base_row.saturating_add(max_offset), cols.saturating_sub(1))
    } else {
        (base_row.saturating_add(raw_offset), pos.column % cols)
    }
}

/// Physical terminal rows occupied by a line of `line_width` display columns
/// inside a terminal of `columns` width.
fn physical_rows(line_width: u16, columns: Option<u16>) -> usize {
    let Some(cols) = columns.filter(|&width| width > 0) else {
        return 1;
    };
    if line_width == 0 {
        1
    } else {
        usize::from(line_width.saturating_sub(1) / cols).saturating_add(1)
    }
}
