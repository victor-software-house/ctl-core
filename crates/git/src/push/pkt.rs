//! Git Smart HTTP pkt-line binary codec (`gitprotocol-common(5)`).

use std::io::Write as _;

use super::{PushError, sanitize_text};

#[derive(Debug, PartialEq, Eq)]
pub(super) enum PktLine {
    Flush,
    Delim,
    ResponseEnd,
    Payload(Vec<u8>),
}

pub(super) fn encode_pkt_line(payload: &[u8], out: &mut Vec<u8>) -> Result<(), PushError> {
    let total = payload
        .len()
        .checked_add(4)
        .ok_or_else(|| PushError::Protocol {
            message: "pkt-line length overflow".to_owned(),
        })?;
    if total > 65520 {
        return Err(PushError::Protocol {
            message: "pkt-line payload exceeds 65516 bytes".to_owned(),
        });
    }
    write!(out, "{total:04x}").map_err(|err| PushError::Protocol {
        message: format!("write pkt-line header: {err}"),
    })?;
    out.extend_from_slice(payload);
    Ok(())
}

pub(super) fn parse_pkt_lines(mut input: &[u8], secret: &str) -> Result<Vec<PktLine>, PushError> {
    let mut packets = Vec::new();
    while !input.is_empty() {
        let Some((header, after_header)) = input.split_at_checked(4) else {
            return Err(PushError::Protocol {
                message: "truncated pkt-line length header".to_owned(),
            });
        };
        let len_hex = str::from_utf8(header).map_err(|err| PushError::Protocol {
            message: format!("pkt-line header is not UTF-8: {err}"),
        })?;
        let len = usize::from_str_radix(len_hex, 16).map_err(|err| PushError::Protocol {
            message: sanitize_text(
                &format!("invalid pkt-line hex length {len_hex:?}: {err}"),
                secret,
            ),
        })?;
        match len {
            0 => {
                packets.push(PktLine::Flush);
                input = after_header;
            }
            1 => {
                packets.push(PktLine::Delim);
                input = after_header;
            }
            2 => {
                packets.push(PktLine::ResponseEnd);
                input = after_header;
            }
            3 => {
                return Err(PushError::Protocol {
                    message: "invalid pkt-line length 0003".to_owned(),
                });
            }
            n => {
                let payload_len = n - 4;
                let Some((payload, rest)) = after_header.split_at_checked(payload_len) else {
                    return Err(PushError::Protocol {
                        message: format!(
                            "truncated pkt-line payload: expected {n} bytes, got {}",
                            input.len()
                        ),
                    });
                };
                packets.push(PktLine::Payload(payload.to_vec()));
                input = rest;
            }
        }
    }
    Ok(packets)
}
