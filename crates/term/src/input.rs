//! Safe Unix raw terminal mode and escape-sequence keyboard decoding.
//!
//! Uses `rustix`'s safe `termios`, `event::poll`, and `stdio` wrappers so the
//! crate stays completely free of `unsafe` code.

use std::io::{self, IsTerminal, Read};
use std::time::Duration;

#[cfg(unix)]
use rustix::event::{PollFd, PollFlags, Timespec, poll};
#[cfg(unix)]
use rustix::io::{self as unix_io, Errno};
#[cfg(unix)]
use rustix::stdio::stdin as raw_stdin_fd;
#[cfg(unix)]
use rustix::termios::{OptionalActions, OutputModes, Termios, tcgetattr, tcsetattr};

/// Default timeout used when probing stdin after an `ESC` byte to distinguish
/// a standalone Escape keypress from an ANSI escape sequence.
pub const DEFAULT_ESCAPE_TIMEOUT: Duration = Duration::from_millis(25);

/// A decoded terminal key event.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum Key {
    /// Up arrow.
    Up,
    /// Down arrow.
    Down,
    /// Left arrow.
    Left,
    /// Right arrow.
    Right,
    /// Home key.
    Home,
    /// End key.
    End,
    /// Page Up key.
    PageUp,
    /// Page Down key.
    PageDown,
    /// Enter / Return key (`\r` or `\n`).
    Enter,
    /// Space bar (`0x20`).
    Space,
    /// Tab key (`0x09`).
    Tab,
    /// Reverse tab (`Shift+Tab`, `ESC [ Z`).
    BackTab,
    /// Backspace key (`0x08` or `0x7f`).
    Backspace,
    /// Forward delete key (`ESC [ 3 ~`).
    Delete,
    /// Standalone Escape key (`0x1b`).
    Escape,
    /// Control modified ASCII letter, stored lowercase (`Ctrl('c')`, etc.).
    Ctrl(char),
    /// Printable character (ASCII or UTF-8 scalar value).
    Char(char),
    /// An unrecognised or malformed escape sequence whose bytes were drained.
    Unknown,
    /// End of input stream.
    Eof,
}

/// How [`KeyReader`] distinguishes a standalone `ESC` keypress from a
/// multi-byte escape sequence.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum EscapeProbe {
    /// Read from a buffered or scripted byte stream without OS polling.
    ///
    /// A lone `ESC` at EOF or an `ESC` not followed by `[` or `O` yields
    /// [`Key::Escape`], keeping any non-sequence byte buffered for the next
    /// key read.
    Direct,
    /// Poll standard input for up to the given duration after `ESC`.
    ///
    /// If no byte arrives before the timeout expires, [`Key::Escape`] is
    /// returned immediately without blocking. If a non-sequence byte (neither
    /// `[` nor `O`) arrives, [`Key::Escape`] is returned and that byte stays
    /// buffered for the next key read.
    StdinTimeout(Duration),
}

/// RAII guard that switches Unix standard input into raw mode and restores the
/// original terminal attributes on drop.
///
/// Output post-processing (`OPOST`) stays enabled so newline translation
/// (`\n` to `\r\n`) continues to work cleanly across live redraws.
#[derive(Debug)]
pub struct RawGuard {
    #[cfg(unix)]
    saved: Termios,
}

impl RawGuard {
    /// Whether standard input is attached to an interactive terminal.
    #[must_use]
    pub fn is_stdin_terminal() -> bool {
        io::stdin().is_terminal()
    }

    /// Put standard input into raw mode and return a guard that restores the
    /// saved `termios` state on drop.
    ///
    /// # Errors
    ///
    /// Returns [`io::ErrorKind::Unsupported`] on non-Unix platforms, or any
    /// operating-system error from `tcgetattr` / `tcsetattr` (such as `ENOTTY`
    /// when standard input is not a terminal).
    pub fn enter() -> io::Result<Self> {
        #[cfg(unix)]
        {
            let fd = raw_stdin_fd();
            let saved = tcgetattr(fd).map_err(io::Error::from)?;
            let mut raw = saved.clone();
            raw.make_raw();
            raw.output_modes.insert(OutputModes::OPOST);
            tcsetattr(fd, OptionalActions::Now, &raw).map_err(io::Error::from)?;
            Ok(Self { saved })
        }
        #[cfg(not(unix))]
        {
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "raw terminal mode requires a Unix terminal",
            ))
        }
    }
}

#[cfg(unix)]
impl Drop for RawGuard {
    fn drop(&mut self) {
        let _ = tcsetattr(raw_stdin_fd(), OptionalActions::Now, &self.saved);
    }
}

/// Unbuffered reader directly over standard input's file descriptor.
///
/// Avoids `std::io::Stdin`'s internal line buffer so interactive byte-by-byte
/// reads and `poll` readiness checks stay synchronised.
#[derive(Debug, Default)]
pub struct RawStdin;

impl RawStdin {
    /// Construct an unbuffered standard input reader.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl Read for RawStdin {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        #[cfg(unix)]
        {
            let fd = raw_stdin_fd();
            loop {
                match unix_io::read(fd, &mut *buf) {
                    Ok(count) => return Ok(count),
                    Err(Errno::INTR) => {}
                    Err(err) => return Err(io::Error::from(err)),
                }
            }
        }
        #[cfg(not(unix))]
        {
            let _ = buf;
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "unbuffered raw stdin requires a Unix terminal",
            ))
        }
    }
}

/// Decodes raw terminal bytes from `R` into structured [`Key`] events.
#[derive(Debug)]
pub struct KeyReader<R> {
    reader: R,
    probe: EscapeProbe,
    pending: Option<u8>,
}

impl<R: Read> KeyReader<R> {
    /// Wrap `reader` with the chosen [`EscapeProbe`] strategy.
    #[must_use]
    pub const fn new(reader: R, probe: EscapeProbe) -> Self {
        Self {
            reader,
            probe,
            pending: None,
        }
    }

    /// Borrow the underlying reader.
    #[must_use]
    pub const fn get_ref(&self) -> &R {
        &self.reader
    }

    /// Read and decode the next [`Key`] event.
    ///
    /// # Errors
    ///
    /// Returns any I/O error raised while reading from the underlying stream.
    pub fn read_key(&mut self) -> io::Result<Key> {
        let Some(first) = self.read_byte()? else {
            return Ok(Key::Eof);
        };
        match first {
            b'\r' | b'\n' => Ok(Key::Enter),
            b'\t' => Ok(Key::Tab),
            b' ' => Ok(Key::Space),
            0x08 | 0x7f => Ok(Key::Backspace),
            0x1b => self.read_escape(),
            byte @ 0x01..=0x1a => Ok(Key::Ctrl(char::from(b'a' + (byte - 1)))),
            byte @ 0x21..=0x7e => Ok(Key::Char(char::from(byte))),
            byte if byte >= 0x80 => self.read_utf8(byte),
            _ => Ok(Key::Unknown),
        }
    }

    fn read_byte(&mut self) -> io::Result<Option<u8>> {
        if let Some(byte) = self.pending.take() {
            return Ok(Some(byte));
        }
        let mut buf = [0u8; 1];
        loop {
            match self.reader.read(&mut buf) {
                Ok(0) => return Ok(None),
                Ok(_) => return Ok(Some(buf[0])),
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                Err(err) => return Err(err),
            }
        }
    }

    fn read_escape(&mut self) -> io::Result<Key> {
        if let EscapeProbe::StdinTimeout(timeout) = self.probe
            && self.pending.is_none()
            && !poll_stdin_ready(timeout)
        {
            return Ok(Key::Escape);
        }

        let Some(second) = self.read_byte()? else {
            return Ok(Key::Escape);
        };

        match second {
            b'[' => self.read_csi(),
            b'O' => self.read_ss3(),
            other => {
                self.pending = Some(other);
                Ok(Key::Escape)
            }
        }
    }

    fn read_csi(&mut self) -> io::Result<Key> {
        let mut params = Vec::new();
        let final_byte = loop {
            let Some(byte) = self.read_byte()? else {
                return Ok(Key::Unknown);
            };
            if (0x30..=0x3f).contains(&byte) {
                if params.len() < 16 {
                    params.push(byte);
                }
            } else if (0x20..=0x2f).contains(&byte) {
                // Intermediate ECMA-48 bytes are drained without affecting key
                // lookup.
            } else {
                break byte;
            }
        };

        Ok(decode_csi(&params, final_byte))
    }

    fn read_ss3(&mut self) -> io::Result<Key> {
        let Some(final_byte) = self.read_byte()? else {
            return Ok(Key::Unknown);
        };
        Ok(match final_byte {
            b'A' => Key::Up,
            b'B' => Key::Down,
            b'C' => Key::Right,
            b'D' => Key::Left,
            b'H' => Key::Home,
            b'F' => Key::End,
            _ => Key::Unknown,
        })
    }

    fn read_utf8(&mut self, first: u8) -> io::Result<Key> {
        let expected_len = if first & 0b1110_0000 == 0b1100_0000 {
            2
        } else if first & 0b1111_0000 == 0b1110_0000 {
            3
        } else if first & 0b1111_1000 == 0b1111_0000 {
            4
        } else {
            return Ok(Key::Unknown);
        };

        let mut bytes = [first, 0, 0, 0];
        for slot in bytes.iter_mut().take(expected_len).skip(1) {
            let Some(next) = self.read_byte()? else {
                return Ok(Key::Unknown);
            };
            *slot = next;
        }
        let decoded = str::from_utf8(&bytes[..expected_len])
            .ok()
            .and_then(|text| text.chars().next());
        Ok(decoded.map_or(Key::Unknown, Key::Char))
    }
}

/// Map an ECMA-48 CSI parameter buffer and final byte to a [`Key`].
fn decode_csi(params: &[u8], final_byte: u8) -> Key {
    match final_byte {
        b'A' => Key::Up,
        b'B' => Key::Down,
        b'C' => Key::Right,
        b'D' => Key::Left,
        b'H' => Key::Home,
        b'F' => Key::End,
        b'Z' => Key::BackTab,
        b'~' => {
            let code = params.split(|&byte| byte == b';').next().unwrap_or(b"");
            match code {
                b"1" | b"7" => Key::Home,
                b"3" => Key::Delete,
                b"4" | b"8" => Key::End,
                b"5" => Key::PageUp,
                b"6" => Key::PageDown,
                _ => Key::Unknown,
            }
        }
        _ => Key::Unknown,
    }
}

#[cfg(unix)]
fn poll_stdin_ready(timeout: Duration) -> bool {
    let Ok(ts) = Timespec::try_from(timeout) else {
        return false;
    };
    let fd = raw_stdin_fd();
    let mut fds = [PollFd::new(&fd, PollFlags::IN)];
    loop {
        match poll(&mut fds, Some(&ts)) {
            Ok(0) => return false,
            Ok(_) => {
                let events = fds[0].revents();
                return events.intersects(PollFlags::IN | PollFlags::HUP);
            }
            Err(Errno::INTR) => {}
            Err(_) => return false,
        }
    }
}

#[cfg(not(unix))]
const fn poll_stdin_ready(_timeout: Duration) -> bool {
    false
}
