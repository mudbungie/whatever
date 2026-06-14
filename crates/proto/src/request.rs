//! Encoding a whole [`Request`] as a frame stream and back.
//!
//! The leading frame is always `meta`; each following frame is one content
//! block carrying its role. On read, consecutive frames with the same role
//! coalesce into one [`Message`].

use std::io::{BufRead, Write};

use crate::error::{ProtoError, Result};
use crate::frame::{read_frame, write_frame, Frame, Header};
use crate::model::{Block, Message, Request, RequestMeta, Role};

/// Write a request as a frame stream: the `meta` frame, then one frame per block.
pub fn write_request<W: Write>(w: &mut W, request: &Request) -> Result<()> {
    let meta = serde_json::to_vec(&request.meta)?;
    write_frame(
        w,
        &Frame {
            header: Header::Meta,
            payload: meta,
        },
    )?;
    for message in &request.messages {
        for block in &message.blocks {
            write_frame(w, &block_to_frame(message.role, block)?)?;
        }
    }
    Ok(())
}

fn block_to_frame(role: Role, block: &Block) -> Result<Frame> {
    Ok(match block {
        Block::Text(text) => Frame {
            header: Header::Text { role },
            payload: text.clone().into_bytes(),
        },
        Block::ToolUse { id, name, input } => Frame {
            header: Header::ToolUse {
                role,
                id: id.clone(),
                name: name.clone(),
            },
            payload: serde_json::to_vec(input)?,
        },
        Block::ToolResult {
            tool_use_id,
            content,
            is_error,
        } => Frame {
            header: Header::ToolResult {
                role,
                tool_use_id: tool_use_id.clone(),
                is_error: *is_error,
            },
            payload: content.clone().into_bytes(),
        },
    })
}

/// Read a whole request back from a frame stream.
pub fn read_request<R: BufRead>(r: &mut R) -> Result<Request> {
    let first = read_frame(r)?.ok_or_else(|| ProtoError::Frame("empty request".to_string()))?;
    let meta: RequestMeta = match first.header {
        Header::Meta => serde_json::from_slice(&first.payload)?,
        _ => {
            return Err(ProtoError::Frame(
                "request must begin with a meta frame".to_string(),
            ))
        }
    };

    let mut messages: Vec<Message> = Vec::new();
    while let Some(frame) = read_frame(r)? {
        let (role, block) = frame_to_block(frame)?;
        match messages.last_mut() {
            Some(last) if last.role == role => last.blocks.push(block),
            _ => messages.push(Message {
                role,
                blocks: vec![block],
            }),
        }
    }
    Ok(Request { meta, messages })
}

fn frame_to_block(frame: Frame) -> Result<(Role, Block)> {
    Ok(match frame.header {
        Header::Meta => {
            return Err(ProtoError::Frame(
                "unexpected meta frame in request body".to_string(),
            ))
        }
        Header::Text { role } => (role, Block::Text(utf8(frame.payload, "text block")?)),
        Header::ToolUse { role, id, name } => (
            role,
            Block::ToolUse {
                id,
                name,
                input: serde_json::from_slice(&frame.payload)?,
            },
        ),
        Header::ToolResult {
            role,
            tool_use_id,
            is_error,
        } => (
            role,
            Block::ToolResult {
                tool_use_id,
                content: utf8(frame.payload, "tool result")?,
                is_error,
            },
        ),
    })
}

fn utf8(bytes: Vec<u8>, what: &str) -> Result<String> {
    String::from_utf8(bytes).map_err(|e| ProtoError::Frame(format!("invalid utf-8 in {what}: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::write_frame;
    use serde_json::json;
    use std::io::Cursor;

    fn meta() -> RequestMeta {
        RequestMeta {
            provider: "anthropic".to_string(),
            model: "claude-opus-4-8".to_string(),
            max_tokens: 256,
            temperature: Some(0.2),
            system: Some("be helpful".to_string()),
            tools: Vec::new(),
        }
    }

    fn round_trip(request: &Request) -> Request {
        let mut buf = Vec::new();
        write_request(&mut buf, request).unwrap();
        read_request(&mut Cursor::new(buf)).unwrap()
    }

    #[test]
    fn full_request_round_trips_and_coalesces_by_role() {
        let request = Request {
            meta: meta(),
            messages: vec![
                Message {
                    role: Role::User,
                    blocks: vec![Block::Text("hello".to_string())],
                },
                Message {
                    role: Role::Assistant,
                    blocks: vec![
                        Block::Text("let me check".to_string()),
                        Block::ToolUse {
                            id: "t1".to_string(),
                            name: "search".to_string(),
                            input: json!({"q": "swallows"}),
                        },
                    ],
                },
                Message {
                    role: Role::User,
                    blocks: vec![Block::ToolResult {
                        tool_use_id: "t1".to_string(),
                        content: "african or european?".to_string(),
                        is_error: false,
                    }],
                },
            ],
        };
        assert_eq!(round_trip(&request), request);
    }

    #[test]
    fn request_with_no_messages_round_trips() {
        let request = Request {
            meta: meta(),
            messages: Vec::new(),
        };
        assert_eq!(round_trip(&request), request);
    }

    #[test]
    fn empty_stream_is_an_error() {
        let err = read_request(&mut Cursor::new(Vec::new())).unwrap_err();
        assert!(matches!(err, ProtoError::Frame(_)));
    }

    #[test]
    fn first_frame_must_be_meta() {
        // a lone text frame, no meta
        let mut buf = Vec::new();
        write_frame(
            &mut buf,
            &Frame {
                header: Header::Text { role: Role::User },
                payload: b"hi".to_vec(),
            },
        )
        .unwrap();
        let err = read_request(&mut Cursor::new(buf)).unwrap_err();
        assert!(matches!(err, ProtoError::Frame(_)));
    }

    #[test]
    fn a_second_meta_frame_in_the_body_is_rejected() {
        let mut buf = Vec::new();
        write_frame(
            &mut buf,
            &Frame {
                header: Header::Meta,
                payload: serde_json::to_vec(&meta()).unwrap(),
            },
        )
        .unwrap();
        write_frame(
            &mut buf,
            &Frame {
                header: Header::Meta,
                payload: b"{}".to_vec(),
            },
        )
        .unwrap();
        let err = read_request(&mut Cursor::new(buf)).unwrap_err();
        assert!(matches!(err, ProtoError::Frame(_)));
    }

    #[test]
    fn bad_meta_payload_is_a_json_error() {
        let mut buf = Vec::new();
        write_frame(
            &mut buf,
            &Frame {
                header: Header::Meta,
                payload: b"{not meta}".to_vec(),
            },
        )
        .unwrap();
        let err = read_request(&mut Cursor::new(buf)).unwrap_err();
        assert!(matches!(err, ProtoError::Json(_)));
    }

    #[test]
    fn invalid_utf8_text_payload_is_a_frame_error() {
        let mut buf = Vec::new();
        write_frame(
            &mut buf,
            &Frame {
                header: Header::Meta,
                payload: serde_json::to_vec(&meta()).unwrap(),
            },
        )
        .unwrap();
        write_frame(
            &mut buf,
            &Frame {
                header: Header::Text { role: Role::User },
                payload: vec![0xff, 0xfe],
            },
        )
        .unwrap();
        let err = read_request(&mut Cursor::new(buf)).unwrap_err();
        assert!(matches!(err, ProtoError::Frame(_)));
    }

    #[test]
    fn invalid_utf8_tool_result_is_a_frame_error() {
        let mut buf = Vec::new();
        write_frame(
            &mut buf,
            &Frame {
                header: Header::Meta,
                payload: serde_json::to_vec(&meta()).unwrap(),
            },
        )
        .unwrap();
        write_frame(
            &mut buf,
            &Frame {
                header: Header::ToolResult {
                    role: Role::User,
                    tool_use_id: "t1".to_string(),
                    is_error: false,
                },
                payload: vec![0xff],
            },
        )
        .unwrap();
        let err = read_request(&mut Cursor::new(buf)).unwrap_err();
        assert!(matches!(err, ProtoError::Frame(_)));
    }

    /// A writer that fails on the first byte, to drive the write error path.
    struct FailWriter;

    impl std::io::Write for FailWriter {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("disk full"))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn write_errors_propagate() {
        let request = Request {
            meta: meta(),
            messages: vec![Message {
                role: Role::User,
                blocks: vec![Block::Text("x".to_string())],
            }],
        };
        assert!(matches!(
            write_request(&mut FailWriter, &request).unwrap_err(),
            ProtoError::Io(_)
        ));
        // flush is part of the Write contract we implement; exercise it too.
        assert!(FailWriter.flush().is_ok());
    }

    #[test]
    fn bad_tool_use_input_json_is_a_json_error() {
        let mut buf = Vec::new();
        write_frame(
            &mut buf,
            &Frame {
                header: Header::Meta,
                payload: serde_json::to_vec(&meta()).unwrap(),
            },
        )
        .unwrap();
        write_frame(
            &mut buf,
            &Frame {
                header: Header::ToolUse {
                    role: Role::Assistant,
                    id: "t1".to_string(),
                    name: "search".to_string(),
                },
                payload: b"{not json}".to_vec(),
            },
        )
        .unwrap();
        let err = read_request(&mut Cursor::new(buf)).unwrap_err();
        assert!(matches!(err, ProtoError::Json(_)));
    }
}
