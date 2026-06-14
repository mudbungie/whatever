//! styx wire protocol — the contract between the context manager (`cx`) and the
//! adapter (`lm`).
//!
//! Two formats live here, both line-oriented and inspectable (see
//! `spec/wire.md`):
//!
//! - the **request**, a framed stream written by `cx` and read by `lm`
//!   ([`write_request`] / [`read_request`]), and
//! - the **response**, an NDJSON stream of [`Event`]s written by `lm` and read by
//!   `cx` ([`write_event`] / [`read_event`]).
//!
//! This crate is the reference implementation of that format; the on-wire bytes
//! are the real contract.

#![forbid(unsafe_code)]

mod error;
mod event;
mod frame;
mod model;
mod request;

pub use error::{ProtoError, Result};
pub use event::{read_event, write_event, Event, StopReason, Usage};
pub use frame::{read_frame, write_frame, Frame, Header};
pub use model::{Block, Message, Request, RequestMeta, Role, ToolDef};
pub use request::{read_request, write_request};
