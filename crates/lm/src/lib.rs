//! styx adapter (`lm`) — a stateless LLM provider filter.
//!
//! `lm` reads a canonical [framed request](styx_proto) on stdin, translates it to
//! a provider API call (Anthropic's Messages API), and writes the provider's
//! streaming response back as canonical NDJSON [events](styx_proto::Event) on
//! stdout. It holds no state across invocations; within a single response it
//! tracks only the few integers needed to assemble the final usage event.
//!
//! The provider call lives behind the [`Transport`] seam so the whole
//! translation pipeline ([`run`]) is testable without a network. The thin
//! environment/stdio glue lives in the binary's `main`.

#![forbid(unsafe_code)]

mod error;
mod run;
mod sse;
mod translate;
mod transport;

pub use error::LmError;
pub use run::run;
pub use sse::SseReader;
pub use translate::{request_to_body, Translator};
pub use transport::{Transport, TransportError, UreqTransport};
