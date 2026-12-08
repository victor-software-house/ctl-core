//! Cursor-managed live redraw regions built on [`Encoder`].
//!
//! `ctl-term` stays the sole emitter of escape sequences in the workspace:
//! callers render [`Line`]s through `ctl-layout` and hand them here to redraw
//! in place, clear, or commit permanently.

use std::io::{self, Write};

use ctl_text::Line;

use crate::encode::Encoder;
use crate::hyperlink::Hyperlinks;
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

/// Manages an active terminal region that redraws [`Line`] frames through
/// [`Encoder`].
///
/// In [`RedrawMode::InPlace`], [`LiveRegion::redraw`] hides the cursor on the
/// first frame, rewinds over previously drawn physical rows, clears trailing
/// cells, and writes the new frame. [`LiveRegion::commit`] replaces the active
/// frame with permanent lines and restores the cursor. In
/// [`RedrawMode::Append`], no cursor-control escape sequences are written.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LiveRegion {
    encoder: Encoder,
    mode: RedrawMode,
    columns: Option<u16>,
    drawn_lines: usize,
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
        region.columns = terminal.width().filter(|&width| width > 0);
        region
    }

    /// Set the physical terminal column width used to count wrapped rows when
    /// rewinding an in-place frame. Passing `0` clears the width bound.
    #[must_use]
    pub const fn with_columns(mut self, columns: u16) -> Self {
        self.columns = if columns > 0 { Some(columns) } else { None };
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

    /// Replace the active frame with `lines`.
    ///
    /// # Errors
    ///
    /// Returns any I/O error raised while writing or flushing `writer`.
    pub fn redraw<W: Write>(&mut self, writer: &mut W, lines: &[Line]) -> io::Result<()> {
        let mut out = String::new();
        if self.mode == RedrawMode::InPlace {
            if !self.cursor_hidden {
                out.push_str(HIDE_CURSOR);
                self.cursor_hidden = true;
            }
            self.push_rewind(&mut out);
        }
        out.push_str(&self.encoder.encode(lines));
        writer.write_all(out.as_bytes())?;
        writer.flush()?;
        self.drawn_lines = if self.mode == RedrawMode::InPlace {
            lines
                .iter()
                .map(|line| physical_rows(line.width(), self.columns))
                .sum()
        } else {
            0
        };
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
        Ok(())
    }

    /// Finish the live region by restoring the cursor if hidden and resetting
    /// the active frame line count.
    ///
    /// # Errors
    ///
    /// Returns any I/O error raised while writing or flushing `writer`.
    pub fn finish<W: Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.drawn_lines = 0;
        self.show_cursor(writer)
    }

    fn push_rewind(&self, out: &mut String) {
        if self.drawn_lines > 0 {
            out.push('\r');
            out.push_str("\u{1b}[");
            out.push_str(&self.drawn_lines.to_string());
            out.push('A');
            out.push_str(CLEAR_TO_END);
        }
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
