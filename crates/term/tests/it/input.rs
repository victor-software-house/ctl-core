//! Integration tests for [`KeyReader`] escape sequence, Alt/Option word keys,
//! bracketed paste, and UTF-8 decoding.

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
fn decodes_ss3_sequences_and_modified_csi_word_arrows() {
    let stream = b"\x1bOA\x1bOB\x1bOC\x1bOD\x1bOH\x1bOF\x1b[1;5A\x1b[1;3D\x1b[1;3C\x1b[1;5D\x1b[1;5C\x1b[99;2~x";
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
            Key::WordLeft,
            Key::WordRight,
            Key::WordLeft,
            Key::WordRight,
            Key::Unknown,
            Key::Char('x'),
        ]
    );
}

#[test]
fn decodes_alt_option_keys_and_alt_backspace() {
    let stream = b"\x1bb\x1bf\x1bd\x1bB\x1b\x7f\x1b\x08";
    assert_eq!(
        decode_all(stream),
        [
            Key::Alt('b'),
            Key::Alt('f'),
            Key::Alt('d'),
            Key::Alt('b'),
            Key::AltBackspace,
            Key::AltBackspace,
        ]
    );
}

#[test]
fn decodes_bracketed_paste_stripping_newlines_and_expanding_tabs() {
    let mut stream = Vec::new();
    stream.extend_from_slice(b"\x1b[200~hello\tworld\r\n");
    stream.extend_from_slice("日本\n".as_bytes());
    stream.extend_from_slice(b"\x1b[201~\r");
    assert_eq!(
        decode_all(&stream),
        [
            Key::Char('h'),
            Key::Char('e'),
            Key::Char('l'),
            Key::Char('l'),
            Key::Char('o'),
            Key::Space,
            Key::Char('w'),
            Key::Char('o'),
            Key::Char('r'),
            Key::Char('l'),
            Key::Char('d'),
            Key::Char('日'),
            Key::Char('本'),
            Key::Enter,
        ]
    );
    assert_eq!(decode_all(b"\x1b[200~\x1b[201~a"), [Key::Char('a')]);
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
fn decodes_standalone_escape_and_preserves_following_non_alt_key_in_direct_mode() {
    assert_eq!(decode_all(b"\x1b"), [Key::Escape]);
    assert_eq!(decode_all(b"\x1b\r"), [Key::Escape, Key::Enter]);
    assert_eq!(decode_all(b"\x1b1"), [Key::Escape, Key::Char('1')]);
}

#[test]
fn handles_truncated_sequences_and_invalid_utf8_without_panicking() {
    assert_eq!(decode_all(b"\x1b["), [Key::Unknown]);
    assert_eq!(decode_all(b"\x1bO"), [Key::Unknown]);
    assert_eq!(decode_all(&[0xff, b'a']), [Key::Unknown, Key::Char('a')]);
    assert_eq!(decode_all(&[0xc3]), [Key::Unknown]);
    assert_eq!(decode_all(b"\x1b[200~ab"), [Key::Char('a'), Key::Char('b')]);
}
