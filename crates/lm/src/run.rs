//! The adapter pipeline: stdin request → provider stream → stdout events.

use std::io::{BufRead, Write};

use serde_json::Value;

use styx_proto::{read_request, write_event, Event};

use crate::error::LmError;
use crate::sse::SseReader;
use crate::translate::{request_to_body, Translator};
use crate::transport::{Transport, TransportError};

/// Read a canonical request from `input`, drive `transport`, and write canonical
/// response events to `output`.
///
/// Provider-side problems are surfaced *in band* as an [`Event::Error`] on the
/// output stream (so a watcher sees them like any other event); only a failure to
/// read the request or to reach the provider at all returns `Err`.
pub fn run<R: BufRead, W: Write, T: Transport>(
    mut input: R,
    mut output: W,
    transport: &T,
) -> Result<(), LmError> {
    let request = read_request(&mut input)?;
    let body = serde_json::to_vec(&request_to_body(&request))?;

    match transport.stream(&body) {
        Ok(reader) => {
            let mut sse = SseReader::new(reader);
            let mut translator = Translator::new();
            while let Some(data) = sse.next_data()? {
                match serde_json::from_str::<Value>(&data) {
                    Ok(value) => {
                        for event in translator.push(&value) {
                            write_event(&mut output, &event)?;
                        }
                    }
                    Err(e) => write_event(
                        &mut output,
                        &Event::Error {
                            message: format!("malformed event from provider: {e}"),
                        },
                    )?,
                }
            }
            output.flush()?;
            Ok(())
        }
        Err(TransportError::Http { status, body }) => {
            write_event(
                &mut output,
                &Event::Error {
                    message: format!("provider returned status {status}: {body}"),
                },
            )?;
            output.flush()?;
            Ok(())
        }
        Err(TransportError::Io(message)) => Err(LmError::Transport(message)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use styx_proto::{write_request, Block, Message, Request, RequestMeta, Role};

    struct Fake(Result<Vec<u8>, TransportError>);

    impl Transport for Fake {
        fn stream(&self, _body: &[u8]) -> Result<Box<dyn BufRead>, TransportError> {
            match &self.0 {
                Ok(bytes) => Ok(Box::new(Cursor::new(bytes.clone()))),
                Err(TransportError::Http { status, body }) => Err(TransportError::Http {
                    status: *status,
                    body: body.clone(),
                }),
                Err(TransportError::Io(m)) => Err(TransportError::Io(m.clone())),
            }
        }
    }

    fn request_bytes() -> Vec<u8> {
        let request = Request {
            meta: RequestMeta {
                provider: "anthropic".to_string(),
                model: "m".to_string(),
                max_tokens: 8,
                temperature: None,
                system: None,
                tools: Vec::new(),
            },
            messages: vec![Message {
                role: Role::User,
                blocks: vec![Block::Text("hi".to_string())],
            }],
        };
        let mut buf = Vec::new();
        write_request(&mut buf, &request).unwrap();
        buf
    }

    fn run_with(transport: Fake, input: Vec<u8>) -> (Result<(), LmError>, String) {
        let mut out = Vec::new();
        let result = run(Cursor::new(input), &mut out, &transport);
        (result, String::from_utf8(out).unwrap())
    }

    #[test]
    fn happy_path_streams_translated_events() {
        let sse = "data: {\"type\":\"message_start\",\"message\":{\"model\":\"m\",\"usage\":{\"input_tokens\":1}}}\n\n\
                   data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"hi\"}}\n\n\
                   data: {\"type\":\"message_stop\"}\n\n";
        let (result, out) = run_with(Fake(Ok(sse.as_bytes().to_vec())), request_bytes());
        assert!(result.is_ok());
        assert!(out.contains("\"type\":\"message_start\""));
        assert!(out.contains("\"type\":\"text_delta\""));
        assert!(out.contains("\"type\":\"message_stop\""));
    }

    #[test]
    fn malformed_event_becomes_an_error_event() {
        let (result, out) = run_with(Fake(Ok(b"data: not json\n\n".to_vec())), request_bytes());
        assert!(result.is_ok());
        assert!(out.contains("malformed event from provider"));
    }

    #[test]
    fn http_error_becomes_an_error_event() {
        let (result, out) = run_with(
            Fake(Err(TransportError::Http {
                status: 429,
                body: "slow down".to_string(),
            })),
            request_bytes(),
        );
        assert!(result.is_ok());
        assert!(out.contains("provider returned status 429"));
        assert!(out.contains("slow down"));
    }

    #[test]
    fn connection_error_is_returned() {
        let (result, _out) = run_with(
            Fake(Err(TransportError::Io("refused".to_string()))),
            request_bytes(),
        );
        assert!(matches!(result, Err(LmError::Transport(_))));
    }

    #[test]
    fn invalid_request_on_stdin_is_an_error() {
        let (result, _out) = run_with(Fake(Ok(Vec::new())), b"garbage\n".to_vec());
        assert!(matches!(result, Err(LmError::Proto(_))));
    }

    /// A writer that fails every write, to drive the output error paths.
    struct FailWriter;

    impl Write for FailWriter {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("broken pipe"))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn write_failure_while_emitting_a_malformed_error_propagates() {
        let result = run(
            Cursor::new(request_bytes()),
            FailWriter,
            &Fake(Ok(b"data: not json\n\n".to_vec())),
        );
        assert!(result.is_err());
    }

    #[test]
    fn write_failure_while_emitting_an_http_error_propagates() {
        let result = run(
            Cursor::new(request_bytes()),
            FailWriter,
            &Fake(Err(TransportError::Http {
                status: 500,
                body: "boom".to_string(),
            })),
        );
        assert!(result.is_err());
    }

    #[test]
    fn failwriter_flush_is_exercised() {
        assert!(FailWriter.flush().is_ok());
    }
}
