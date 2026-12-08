//! Integration tests for [`KeyReader`] escape sequence and UTF-8 decoding.

use std::io::Cursor;

use ctl_term::{EscapeProbe, Key, KeyReader};

#[expect(
    clippy::expect_used,
    reason = "test helper reading an in-memory byte cursor"
)]
fn decode_all(bytes: &[u8]) -> Vec<Key> {
    let mut reader = KeyReader::new(Cursor::new(bytes), EscapeProbe::Direct);
    let mut keys = Vec::new();
    loop {
        let key = reader.read_key().expect("reading cursor succeeds");
        if key == Key::Eof {
            break;
        }
        keys.push(key);
    }
    keys
}

#[test]
fn decodes_csi_arrows_navigation_and_backtab() {
    let stream = b"\x1b[A\x1b[B\x1b[C\x1b[D\x1b[H\x1b[F\x1b[Z\x1b[3~\x1b[5~\x1b[6~\x1b[1~\x1b[4~";
    assert_eq!(
        decode_all(stream),
        [
            Key::Up,
            Key::Down,
            Key::Right,
            Key::Left,
            Key::Home,
            Key::End,
            Key::BackTab,
            Key::Delete,
            Key::PageUp,
            Key::PageDown,
            Key::Home,
            Key::End,
        ]
    );
}

#[test]
fn decodes_ss3_sequences_and_drains_modified_csi_cleanly() {
    let stream = b"\x1bOA\x1bOB\x1bOC\x1bOD\x1bOH\x1bOF\x1b[1;5A\x1b[99;2~x";
    assert_eq!(
        decode_all(stream),
        [
            Key::Up,
            Key::Down,
            Key::Right,
            Key::Left,
            Key::Home,
            Key::End,
            Key::Up,
            Key::Unknown,
            Key::Char('x'),
        ]
    );
}

#[test]
fn decodes_control_keys_printable_ascii_and_utf8() {
    let mut stream = Vec::new();
    stream.extend_from_slice(b"\r\n\t \x08\x7f\x03\x04\x15aZ");
    stream.extend_from_slice("é日本🦀".as_bytes());
    assert_eq!(
        decode_all(&stream),
        [
            Key::Enter,
            Key::Enter,
            Key::Tab,
            Key::Space,
            Key::Backspace,
            Key::Backspace,
            Key::Ctrl('c'),
            Key::Ctrl('d'),
            Key::Ctrl('u'),
            Key::Char('a'),
            Key::Char('Z'),
            Key::Char('é'),
            Key::Char('日'),
            Key::Char('本'),
            Key::Char('🦀'),
        ]
    );
}

#[test]
fn decodes_standalone_escape_and_preserves_following_key_in_direct_mode() {
    assert_eq!(decode_all(b"\x1b"), [Key::Escape]);
    assert_eq!(decode_all(b"\x1b\r"), [Key::Escape, Key::Enter]);
    assert_eq!(decode_all(b"\x1bq"), [Key::Escape, Key::Char('q')]);
}

#[test]
fn handles_truncated_sequences_and_invalid_utf8_without_panicking() {
    assert_eq!(decode_all(b"\x1b["), [Key::Unknown]);
    assert_eq!(decode_all(b"\x1bO"), [Key::Unknown]);
    assert_eq!(decode_all(&[0xff, b'a']), [Key::Unknown, Key::Char('a')]);
    assert_eq!(decode_all(&[0xc3]), [Key::Unknown]);
}
