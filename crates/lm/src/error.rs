//! The adapter's error type.

use std::fmt;

use styx_proto::ProtoError;

/// Anything that can go wrong running the adapter.
#[derive(Debug)]
pub enum LmError {
    /// The request on stdin was not a valid styx wire stream.
    Proto(ProtoError),
    /// JSON (de)serialization of a provider payload failed.
    Json(serde_json::Error),
    /// An I/O failure writing the response.
    Io(std::io::Error),
    /// A configuration problem (e.g. a missing API key).
    Config(String),
    /// The provider could not be reached (connection-level failure).
    Transport(String),
}

impl fmt::Display for LmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LmError::Proto(e) => write!(f, "request error: {e}"),
            LmError::Json(e) => write!(f, "json error: {e}"),
            LmError::Io(e) => write!(f, "io error: {e}"),
            LmError::Config(m) => write!(f, "configuration error: {m}"),
            LmError::Transport(m) => write!(f, "transport error: {m}"),
        }
    }
}

impl std::error::Error for LmError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            LmError::Proto(e) => Some(e),
            LmError::Json(e) => Some(e),
            LmError::Io(e) => Some(e),
            LmError::Config(_) | LmError::Transport(_) => None,
        }
    }
}

impl From<ProtoError> for LmError {
    fn from(e: ProtoError) -> Self {
        LmError::Proto(e)
    }
}

impl From<serde_json::Error> for LmError {
    fn from(e: serde_json::Error) -> Self {
        LmError::Json(e)
    }
}

impl From<std::io::Error> for LmError {
    fn from(e: std::io::Error) -> Self {
        LmError::Io(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one_of_each() -> Vec<LmError> {
        vec![
            LmError::from(ProtoError::Frame("bad".to_string())),
            LmError::from(serde_json::from_str::<i32>("x").unwrap_err()),
            LmError::from(std::io::Error::other("boom")),
            LmError::Config("no key".to_string()),
            LmError::Transport("refused".to_string()),
        ]
    }

    #[test]
    fn display_and_debug_cover_every_variant() {
        for e in one_of_each() {
            assert!(!format!("{e}").is_empty());
            assert!(!format!("{e:?}").is_empty());
        }
    }

    #[test]
    fn source_is_present_only_for_wrapped_errors() {
        use std::error::Error;
        let errs = one_of_each();
        assert!(errs[0].source().is_some()); // Proto
        assert!(errs[1].source().is_some()); // Json
        assert!(errs[2].source().is_some()); // Io
        assert!(errs[3].source().is_none()); // Config
        assert!(errs[4].source().is_none()); // Transport
    }
}
