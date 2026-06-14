//! Error type shared across the protocol codec.

use std::fmt;

/// Anything that can go wrong reading or writing a styx wire stream.
#[derive(Debug)]
pub enum ProtoError {
    /// An underlying I/O failure (short read, broken pipe, ...).
    Io(std::io::Error),
    /// A payload or header that was not valid JSON.
    Json(serde_json::Error),
    /// A structurally invalid frame or request (bad terminator, missing meta, ...).
    Frame(String),
}

impl fmt::Display for ProtoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProtoError::Io(e) => write!(f, "io error: {e}"),
            ProtoError::Json(e) => write!(f, "json error: {e}"),
            ProtoError::Frame(m) => write!(f, "frame error: {m}"),
        }
    }
}

impl std::error::Error for ProtoError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ProtoError::Io(e) => Some(e),
            ProtoError::Json(e) => Some(e),
            ProtoError::Frame(_) => None,
        }
    }
}

impl From<std::io::Error> for ProtoError {
    fn from(e: std::io::Error) -> Self {
        ProtoError::Io(e)
    }
}

impl From<serde_json::Error> for ProtoError {
    fn from(e: serde_json::Error) -> Self {
        ProtoError::Json(e)
    }
}

/// Convenience alias for results from this crate.
pub type Result<T> = std::result::Result<T, ProtoError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_covers_every_variant() {
        let io = ProtoError::from(std::io::Error::other("boom"));
        let json = ProtoError::from(serde_json::from_str::<i32>("nope").unwrap_err());
        let frame = ProtoError::Frame("bad".to_string());

        assert!(format!("{io}").starts_with("io error:"));
        assert!(format!("{json}").starts_with("json error:"));
        assert_eq!(format!("{frame}"), "frame error: bad");
    }

    #[test]
    fn source_is_present_only_for_wrapped_errors() {
        use std::error::Error;

        let io = ProtoError::from(std::io::Error::other("boom"));
        let json = ProtoError::from(serde_json::from_str::<i32>("nope").unwrap_err());
        let frame = ProtoError::Frame("bad".to_string());

        assert!(io.source().is_some());
        assert!(json.source().is_some());
        assert!(frame.source().is_none());
    }

    #[test]
    fn debug_is_exercised() {
        let frame = ProtoError::Frame("bad".to_string());
        assert!(format!("{frame:?}").contains("Frame"));
    }
}
