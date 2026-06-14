//! The response stream: NDJSON events written by `lm`, read by `cx`.

use std::io::{BufRead, Write};

use serde::{Deserialize, Serialize};

use crate::error::Result;

/// Why the model stopped generating.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    EndTurn,
    MaxTokens,
    ToolUse,
    StopSequence,
}

/// Token accounting for a turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
}

/// One normalized streaming event. `"type"`-tagged on the wire (snake_case).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    /// The turn has begun on the named model.
    MessageStart { model: String },
    /// A chunk of assistant text.
    TextDelta { text: String },
    /// A tool-use block opened.
    ToolUseStart { id: String, name: String },
    /// A chunk of the streaming tool-input JSON.
    ToolInputDelta { partial_json: String },
    /// The current content block closed.
    ContentBlockStop,
    /// The turn ended.
    MessageStop {
        stop_reason: StopReason,
        usage: Usage,
    },
    /// The provider (or adapter) reported an error.
    Error { message: String },
}

/// Write one event as a line of NDJSON.
pub fn write_event<W: Write>(w: &mut W, event: &Event) -> Result<()> {
    let line = serde_json::to_string(event)?;
    w.write_all(line.as_bytes())?;
    w.write_all(b"\n")?;
    Ok(())
}

/// Read the next event, skipping blank lines, or `None` at end of stream.
pub fn read_event<R: BufRead>(r: &mut R) -> Result<Option<Event>> {
    loop {
        let mut line = String::new();
        if r.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        let trimmed = line.trim_end();
        if trimmed.is_empty() {
            continue;
        }
        return Ok(Some(serde_json::from_str(trimmed)?));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn all_events() -> Vec<Event> {
        vec![
            Event::MessageStart {
                model: "claude-opus-4-8".to_string(),
            },
            Event::TextDelta {
                text: "hello".to_string(),
            },
            Event::ToolUseStart {
                id: "t1".to_string(),
                name: "search".to_string(),
            },
            Event::ToolInputDelta {
                partial_json: "{\"q\":".to_string(),
            },
            Event::ContentBlockStop,
            Event::MessageStop {
                stop_reason: StopReason::EndTurn,
                usage: Usage {
                    input_tokens: 10,
                    output_tokens: 20,
                },
            },
            Event::Error {
                message: "rate limited".to_string(),
            },
        ]
    }

    #[test]
    fn every_event_round_trips_through_ndjson() {
        let mut buf = Vec::new();
        for event in all_events() {
            write_event(&mut buf, &event).unwrap();
        }
        let mut cur = Cursor::new(buf);
        let mut read = Vec::new();
        while let Some(event) = read_event(&mut cur).unwrap() {
            read.push(event);
        }
        assert_eq!(read, all_events());
    }

    #[test]
    fn debug_and_clone_are_exercised() {
        for event in all_events() {
            assert_eq!(event.clone(), event);
            assert!(!format!("{event:?}").is_empty());
        }
        // the Copy helper types too
        let reason = StopReason::MaxTokens;
        let usage = Usage {
            input_tokens: 1,
            output_tokens: 2,
        };
        assert_eq!(reason, StopReason::MaxTokens);
        assert_eq!(usage, usage);
        assert!(format!("{reason:?}").contains("MaxTokens"));
        assert!(format!("{usage:?}").contains("input_tokens"));
    }

    #[test]
    fn every_stop_reason_round_trips() {
        for reason in [
            StopReason::EndTurn,
            StopReason::MaxTokens,
            StopReason::ToolUse,
            StopReason::StopSequence,
        ] {
            let s = serde_json::to_string(&reason).unwrap();
            assert_eq!(serde_json::from_str::<StopReason>(&s).unwrap(), reason);
        }
    }

    #[test]
    fn blank_lines_are_skipped() {
        let mut cur = Cursor::new(b"\n\n{\"type\":\"content_block_stop\"}\n".to_vec());
        assert_eq!(read_event(&mut cur).unwrap(), Some(Event::ContentBlockStop));
        assert_eq!(read_event(&mut cur).unwrap(), None);
    }

    #[test]
    fn empty_stream_yields_none() {
        let mut cur = Cursor::new(Vec::new());
        assert_eq!(read_event(&mut cur).unwrap(), None);
    }

    #[test]
    fn unknown_event_type_is_an_error() {
        let mut cur = Cursor::new(b"{\"type\":\"nope\"}\n".to_vec());
        assert!(read_event(&mut cur).is_err());
    }
}
