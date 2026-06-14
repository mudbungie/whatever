//! A minimal Server-Sent Events reader.
//!
//! We only need the `data:` payloads — Anthropic puts a JSON object (carrying its
//! own `type`) on every event's data — so this collects the `data:` lines of one
//! event and ignores `event:`, `id:`, and `:` comment lines.

use std::io::BufRead;

/// Pulls one SSE event's data payload at a time off a [`BufRead`].
pub struct SseReader<R: BufRead> {
    inner: R,
}

impl<R: BufRead> SseReader<R> {
    /// Wrap a reader.
    pub fn new(inner: R) -> Self {
        Self { inner }
    }

    /// The concatenated `data:` payload of the next event, or `None` at end of
    /// stream. Multiple `data:` lines in one event are joined with `\n`.
    pub fn next_data(&mut self) -> std::io::Result<Option<String>> {
        let mut data = String::new();
        let mut have = false;
        loop {
            let mut line = String::new();
            if self.inner.read_line(&mut line)? == 0 {
                return Ok(if have { Some(data) } else { None });
            }
            let line = line.trim_end_matches(['\r', '\n']);
            if line.is_empty() {
                if have {
                    return Ok(Some(data));
                }
                continue;
            }
            if let Some(rest) = line.strip_prefix("data:") {
                let rest = rest.strip_prefix(' ').unwrap_or(rest);
                if have {
                    data.push('\n');
                }
                data.push_str(rest);
                have = true;
            }
            // event:, id:, and `:` comments are ignored.
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn collect(input: &str) -> Vec<String> {
        let mut sse = SseReader::new(Cursor::new(input.as_bytes().to_vec()));
        let mut out = Vec::new();
        while let Some(d) = sse.next_data().unwrap() {
            out.push(d);
        }
        out
    }

    #[test]
    fn reads_events_separated_by_blank_lines() {
        let input = "event: message_start\ndata: {\"a\":1}\n\ndata: {\"b\":2}\n\n";
        assert_eq!(collect(input), vec!["{\"a\":1}", "{\"b\":2}"]);
    }

    #[test]
    fn joins_multiple_data_lines() {
        let input = "data: line1\ndata: line2\n\n";
        assert_eq!(collect(input), vec!["line1\nline2"]);
    }

    #[test]
    fn ignores_comments_and_other_fields() {
        let input = ": this is a comment\nid: 7\nevent: ping\ndata: {}\n\n";
        assert_eq!(collect(input), vec!["{}"]);
    }

    #[test]
    fn data_without_leading_space_is_kept_verbatim() {
        let input = "data:{\"x\":1}\n\n";
        assert_eq!(collect(input), vec!["{\"x\":1}"]);
    }

    #[test]
    fn handles_crlf_line_endings() {
        let input = "data: {\"x\":1}\r\n\r\n";
        assert_eq!(collect(input), vec!["{\"x\":1}"]);
    }

    #[test]
    fn yields_trailing_event_without_final_blank_line() {
        // stream ends right after the data line (EOF with pending data)
        let input = "data: {\"x\":1}\n";
        assert_eq!(collect(input), vec!["{\"x\":1}"]);
    }

    #[test]
    fn empty_stream_yields_nothing() {
        assert_eq!(collect(""), Vec::<String>::new());
    }

    #[test]
    fn leading_blank_lines_are_skipped() {
        let input = "\n\ndata: {}\n\n";
        assert_eq!(collect(input), vec!["{}"]);
    }
}
