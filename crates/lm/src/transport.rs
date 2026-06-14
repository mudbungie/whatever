//! The provider seam: how a request body becomes a stream of response bytes.
//!
//! [`Transport`] is the trait the pipeline depends on; [`UreqTransport`] is the
//! real Anthropic implementation and the only thing in the adapter that touches
//! the network.

use std::io::{BufRead, BufReader, Read};

use crate::error::LmError;

/// A failure to obtain a response stream.
#[derive(Debug)]
pub enum TransportError {
    /// The provider answered, but with a non-success status (the body is the
    /// provider's error payload).
    Http { status: u16, body: String },
    /// The provider could not be reached at all.
    Io(String),
}

/// Turns a serialized request body into a stream of raw response bytes.
pub trait Transport {
    /// POST `body` and return a reader over the response stream, or a
    /// [`TransportError`].
    fn stream(&self, body: &[u8]) -> Result<Box<dyn BufRead>, TransportError>;
}

/// The real Anthropic Messages transport.
pub struct UreqTransport {
    api_key: String,
    base_url: String,
    version: String,
}

impl UreqTransport {
    /// Read the API key and (optional) base URL from the environment.
    ///
    /// `ANTHROPIC_API_KEY` is required; `ANTHROPIC_BASE_URL` defaults to the
    /// public API and is the seam tests point at a mock server.
    pub fn from_env() -> Result<Self, LmError> {
        let api_key = std::env::var("ANTHROPIC_API_KEY")
            .map_err(|_| LmError::Config("ANTHROPIC_API_KEY is not set".to_string()))?;
        let base_url = std::env::var("ANTHROPIC_BASE_URL")
            .unwrap_or_else(|_| "https://api.anthropic.com".to_string());
        Ok(Self {
            api_key,
            base_url,
            version: "2023-06-01".to_string(),
        })
    }
}

impl Transport for UreqTransport {
    fn stream(&self, body: &[u8]) -> Result<Box<dyn BufRead>, TransportError> {
        let url = format!("{}/v1/messages", self.base_url);
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build()
            .into();
        let response = agent
            .post(&url)
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", &self.version)
            .header("content-type", "application/json")
            .send(body)
            .map_err(|e| TransportError::Io(e.to_string()))?;

        let status = response.status().as_u16();
        let reader = response.into_body().into_reader();
        if (200..300).contains(&status) {
            Ok(Box::new(BufReader::new(reader)))
        } else {
            let mut text = String::new();
            BufReader::new(reader).read_to_string(&mut text).ok();
            Err(TransportError::Http { status, body: text })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;
    use std::sync::Mutex;
    use std::thread;

    // Serializes the env-var manipulation in the from_env tests.
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    /// Spin up a one-shot HTTP server that answers the next connection with the
    /// given status line and body, then return its base URL.
    fn mock(status_line: &str, body: &'static str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let response = format!(
            "HTTP/1.1 {status_line}\r\nContent-Type: text/event-stream\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        thread::spawn(move || {
            if let Ok((mut sock, _)) = listener.accept() {
                let mut buf = [0u8; 8192];
                let _ = sock.read(&mut buf);
                let _ = sock.write_all(response.as_bytes());
            }
        });
        format!("http://{addr}")
    }

    fn transport_at(base_url: String) -> UreqTransport {
        UreqTransport {
            api_key: "test-key".to_string(),
            base_url,
            version: "2023-06-01".to_string(),
        }
    }

    #[test]
    fn stream_returns_a_reader_on_success() {
        let base = mock("200 OK", "data: {\"type\":\"message_stop\"}\n\n");
        let mut reader = transport_at(base).stream(b"{}").unwrap();
        let mut got = String::new();
        reader.read_to_string(&mut got).unwrap();
        assert!(got.contains("message_stop"));
    }

    #[test]
    fn stream_surfaces_http_errors_with_their_body() {
        let base = mock("400 Bad Request", "{\"error\":\"bad request\"}");
        let err = transport_at(base).stream(b"{}").err().unwrap();
        assert!(matches!(&err, TransportError::Http { status: 400, .. }));
        assert!(format!("{err:?}").contains("bad request"));
    }

    #[test]
    fn stream_reports_connection_failure() {
        // bind then drop, so the address refuses connections
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);
        let result = transport_at(format!("http://{addr}")).stream(b"{}");
        assert!(matches!(result, Err(TransportError::Io(_))));
    }

    #[test]
    fn from_env_requires_an_api_key() {
        let _guard = ENV_LOCK.lock().unwrap();
        std::env::remove_var("ANTHROPIC_API_KEY");
        assert!(matches!(UreqTransport::from_env(), Err(LmError::Config(_))));
    }

    #[test]
    fn from_env_reads_key_and_defaults_base_url() {
        let _guard = ENV_LOCK.lock().unwrap();
        std::env::set_var("ANTHROPIC_API_KEY", "k");
        std::env::remove_var("ANTHROPIC_BASE_URL");
        let transport = UreqTransport::from_env().unwrap();
        assert_eq!(transport.api_key, "k");
        assert_eq!(transport.base_url, "https://api.anthropic.com");
        assert_eq!(transport.version, "2023-06-01");
        std::env::remove_var("ANTHROPIC_API_KEY");
    }

    #[test]
    fn transport_error_is_debuggable() {
        assert!(!format!(
            "{:?}",
            TransportError::Http {
                status: 500,
                body: "x".to_string()
            }
        )
        .is_empty());
        assert!(!format!("{:?}", TransportError::Io("y".to_string())).is_empty());
    }
}
