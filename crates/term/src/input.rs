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

/// Maximum UTF-8 bytes accumulated from one bracketed paste block before the
/// reader drains the remaining payload up to `ESC [ 201 ~`.
const MAX_PASTE_BYTES: usize = 64 * 1024;

/// A decoded terminal key event.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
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
    /// Word-backward navigation (`Option+Left` / `Ctrl+Left`).
    WordLeft,
    /// Word-forward navigation (`Option+Right` / `Ctrl+Right`).
    WordRight,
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
    /// Alt/Option-modified backspace (`ESC 0x7f` or `ESC 0x08`).
    AltBackspace,
    /// Forward delete key (`ESC [ 3 ~`).
    Delete,
    /// Standalone Escape key (`0x1b`).
    Escape,
    /// Control modified ASCII letter, stored lowercase (`Ctrl('c')`, etc.).
    Ctrl(char),
    /// Alt/Option modified ASCII letter, stored lowercase (`ESC b`, `ESC f`,
    /// `ESC d`, etc.).
    Alt(char),
    /// Printable character (ASCII or UTF-8 scalar value).
    Char(char),
    /// Sanitized single-line payload from a bracketed paste block
    /// (`ESC [ 200 ~` ... `ESC [ 201 ~`), with CR/LF and control bytes
    /// stripped and tabs expanded to spaces.
    Paste(String),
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
    /// A lone `ESC` at EOF or an `ESC` not followed by a recognised sequence
    /// prefix yields [`Key::Escape`], keeping any non-sequence byte buffered
    /// for the next key read.
    Direct,
    /// Poll standard input for up to the given duration after `ESC`.
    ///
    /// If no byte arrives before the timeout expires, [`Key::Escape`] is
    /// returned immediately without blocking. If a non-sequence byte arrives,
    /// [`Key::Escape`] is returned and that byte stays buffered for the next
    /// key read.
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
///
/// Bracketed paste blocks (`ESC [ 200 ~` ... `ESC [ 201 ~`) are accumulated
/// into a single [`Key::Paste`] event while stripping embedded newlines and
/// control bytes so pasting into a single-line prompt redraws once and never
/// submits accidentally.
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
        loop {
            let Some(first) = self.read_byte()? else {
                return Ok(Key::Eof);
            };
            let key = match first {
                b'\r' | b'\n' => Key::Enter,
                b'\t' => Key::Tab,
                b' ' => Key::Space,
                0x08 | 0x7f => Key::Backspace,
                0x1b => {
                    let Some(key) = self.read_escape()? else {
                        continue;
                    };
                    key
                }
                byte @ 0x01..=0x1a => {
                    Key::Ctrl(char::from(b'a'.saturating_add(byte.saturating_sub(1))))
                }
                byte @ 0x21..=0x7e => Key::Char(char::from(byte)),
                byte if byte >= 0x80 => self.read_utf8(byte)?.map_or(Key::Unknown, Key::Char),
                _ => Key::Unknown,
            };
            return Ok(key);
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

    fn read_bracketed_paste(&mut self) -> io::Result<Option<Key>> {
        let mut text = String::new();
        let mut hit_eof = false;
        loop {
            let Some(first) = self.read_byte()? else {
                hit_eof = true;
                break;
            };
            match first {
                b'\t' | b' ' => {
                    if text.len() < MAX_PASTE_BYTES {
                        text.push(' ');
                    }
                }
                0x1b => {
                    let Some(second) = self.read_byte()? else {
                        hit_eof = true;
                        break;
                    };
                    if second == b'[' {
                        if let Some((params, b'~')) = self.read_csi_raw()?
                            && params == b"201"
                        {
                            break;
                        }
                    } else {
                        self.pending = Some(second);
                    }
                }
                byte @ 0x21..=0x7e => {
                    if text.len() < MAX_PASTE_BYTES {
                        text.push(char::from(byte));
                    }
                }
                byte if byte >= 0x80 => {
                    if let Some(ch) = self.read_utf8(byte)?
                        && text.len().saturating_add(ch.len_utf8()) <= MAX_PASTE_BYTES
                    {
                        text.push(ch);
                    }
                }
                _ => {}
            }
        }
        if text.is_empty() {
            Ok(hit_eof.then_some(Key::Eof))
        } else {
            Ok(Some(Key::Paste(text)))
        }
    }

    fn read_escape(&mut self) -> io::Result<Option<Key>> {
        if let EscapeProbe::StdinTimeout(timeout) = self.probe
            && self.pending.is_none()
            && !poll_stdin_ready(timeout)
        {
            return Ok(Some(Key::Escape));
        }

        let Some(second) = self.read_byte()? else {
            return Ok(Some(Key::Escape));
        };

        match second {
            b'[' => self.read_csi(),
            b'O' => self.read_ss3().map(Some),
            0x08 | 0x7f => Ok(Some(Key::AltBackspace)),
            byte @ (b'a'..=b'z' | b'A'..=b'Z') => {
                Ok(Some(Key::Alt(char::from(byte.to_ascii_lowercase()))))
            }
            other => {
                self.pending = Some(other);
                Ok(Some(Key::Escape))
            }
        }
    }

    fn read_csi(&mut self) -> io::Result<Option<Key>> {
        let Some((params, final_byte)) = self.read_csi_raw()? else {
            return Ok(Some(Key::Unknown));
        };
        if final_byte == b'~' && params == b"200" {
            return self.read_bracketed_paste();
        }
        Ok(Some(decode_csi(&params, final_byte)))
    }

    /// Read CSI parameter bytes (`0x30..=0x3f`), drain intermediate ECMA-48
    /// bytes (`0x20..=0x2f`), and return the parameter buffer with the final
    /// byte.
    fn read_csi_raw(&mut self) -> io::Result<Option<(Vec<u8>, u8)>> {
        let mut params = Vec::new();
        let final_byte = loop {
            let Some(byte) = self.read_byte()? else {
                return Ok(None);
            };
            match byte {
                0x30..=0x3f => {
                    if params.len() < 16 {
                        params.push(byte);
                    }
                }
                0x20..=0x2f => {}
                _ => break byte,
            }
        };
        Ok(Some((params, final_byte)))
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

    fn read_utf8(&mut self, first: u8) -> io::Result<Option<char>> {
        let expected_len = if first & 0b1110_0000 == 0b1100_0000 {
            2
        } else if first & 0b1111_0000 == 0b1110_0000 {
            3
        } else if first & 0b1111_1000 == 0b1111_0000 {
            4
        } else {
            return Ok(None);
        };

        let mut bytes = [first, 0, 0, 0];
        for slot in bytes.iter_mut().take(expected_len).skip(1) {
            let Some(next) = self.read_byte()? else {
                return Ok(None);
            };
            *slot = next;
        }
        Ok(bytes
            .get(..expected_len)
            .and_then(|slice| str::from_utf8(slice).ok())
            .and_then(|text| text.chars().next()))
    }
}

/// Whether a CSI parameter list carries an Alt/Option (`3`), Ctrl (`5`), or
/// Meta (`9`) modifier on its second field (for example `1;3D` or `1;5C`).
fn has_word_modifier(params: &[u8]) -> bool {
    matches!(
        params.split(|&byte| byte == b';').nth(1),
        Some(b"3" | b"5" | b"9")
    )
}

/// Map an ECMA-48 CSI parameter buffer and final byte to a [`Key`].
fn decode_csi(params: &[u8], final_byte: u8) -> Key {
    match final_byte {
        b'A' => Key::Up,
        b'B' => Key::Down,
        b'C' if has_word_modifier(params) => Key::WordRight,
        b'C' => Key::Right,
        b'D' if has_word_modifier(params) => Key::WordLeft,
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
