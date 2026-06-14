//! The framing layer of the request stream.
//!
//! A frame is a compact JSON header line, a `\n`, exactly `len` payload bytes,
//! and a `\n` terminator (see `spec/wire.md`). The payload is opaque here so the
//! caller can move body bytes without escaping them.

use std::io::{BufRead, Write};

use serde::{Deserialize, Serialize};

use crate::error::{ProtoError, Result};
use crate::model::Role;

/// The typed header of a frame — what the payload that follows means.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Header {
    /// Leading frame: payload is the JSON of [`crate::RequestMeta`].
    Meta,
    /// A text block; payload is raw UTF-8.
    Text { role: Role },
    /// A tool-use block; payload is the tool input JSON.
    ToolUse {
        role: Role,
        id: String,
        name: String,
    },
    /// A tool-result block; payload is the raw result content.
    ToolResult {
        role: Role,
        tool_use_id: String,
        is_error: bool,
    },
}

/// A header plus its payload bytes.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub header: Header,
    pub payload: Vec<u8>,
}

/// The on-wire header line: the payload length and the typed header.
#[derive(Serialize, Deserialize)]
struct WireHeader {
    len: usize,
    header: Header,
}

/// Write a single frame: `<header-json>\n<payload>\n`.
pub fn write_frame<W: Write>(w: &mut W, frame: &Frame) -> Result<()> {
    let wire = WireHeader {
        len: frame.payload.len(),
        header: frame.header.clone(),
    };
    let line = serde_json::to_string(&wire)?;
    w.write_all(line.as_bytes())?;
    w.write_all(b"\n")?;
    w.write_all(&frame.payload)?;
    w.write_all(b"\n")?;
    Ok(())
}

/// Read a single frame, or `None` at a clean end of stream.
pub fn read_frame<R: BufRead>(r: &mut R) -> Result<Option<Frame>> {
    let mut line = String::new();
    if r.read_line(&mut line)? == 0 {
        return Ok(None);
    }
    let wire: WireHeader = serde_json::from_str(line.trim_end())?;

    let mut payload = vec![0u8; wire.len];
    r.read_exact(&mut payload)?;

    let mut terminator = [0u8; 1];
    r.read_exact(&mut terminator)?;
    if terminator[0] != b'\n' {
        return Err(ProtoError::Frame("missing frame terminator".to_string()));
    }

    Ok(Some(Frame {
        header: wire.header,
        payload,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn round_trip(frame: &Frame) -> Frame {
        let mut buf = Vec::new();
        write_frame(&mut buf, frame).unwrap();
        let mut cur = Cursor::new(buf);
        read_frame(&mut cur).unwrap().unwrap()
    }

    #[test]
    fn every_header_kind_round_trips() {
        let frames = [
            Frame {
                header: Header::Meta,
                payload: b"{}".to_vec(),
            },
            Frame {
                header: Header::Text { role: Role::User },
                payload: b"hello".to_vec(),
            },
            Frame {
                header: Header::ToolUse {
                    role: Role::Assistant,
                    id: "t1".to_string(),
                    name: "echo".to_string(),
                },
                payload: b"{\"x\":1}".to_vec(),
            },
            Frame {
                header: Header::ToolResult {
                    role: Role::User,
                    tool_use_id: "t1".to_string(),
                    is_error: true,
                },
                payload: b"boom".to_vec(),
            },
        ];
        for frame in &frames {
            assert_eq!(round_trip(frame), *frame);
            // exercise Debug on the header
            assert!(!format!("{:?}", frame.header).is_empty());
        }
    }

    #[test]
    fn empty_stream_yields_none() {
        let mut cur = Cursor::new(Vec::new());
        assert!(read_frame(&mut cur).unwrap().is_none());
    }

    #[test]
    fn empty_payload_is_fine() {
        let frame = Frame {
            header: Header::Text { role: Role::System },
            payload: Vec::new(),
        };
        assert_eq!(round_trip(&frame), frame);
    }

    #[test]
    fn bad_header_json_is_a_json_error() {
        let mut cur = Cursor::new(b"not json\n".to_vec());
        assert!(matches!(
            read_frame(&mut cur).unwrap_err(),
            ProtoError::Json(_)
        ));
    }

    #[test]
    fn truncated_payload_is_an_io_error() {
        // header promises 10 bytes, only 3 follow
        let mut cur = Cursor::new(b"{\"len\":10,\"header\":{\"kind\":\"meta\"}}\nabc".to_vec());
        assert!(matches!(
            read_frame(&mut cur).unwrap_err(),
            ProtoError::Io(_)
        ));
    }

    #[test]
    fn wrong_terminator_is_a_frame_error() {
        // payload "x" is present but followed by 'Z' instead of '\n'
        let mut cur = Cursor::new(b"{\"len\":1,\"header\":{\"kind\":\"meta\"}}\nxZ".to_vec());
        assert!(matches!(
            read_frame(&mut cur).unwrap_err(),
            ProtoError::Frame(_)
        ));
    }
}
