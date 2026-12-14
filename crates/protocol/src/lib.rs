//! The contract between Open Home and its plugins: what a thing is, who may use it, and how both
//! sides talk. It holds no transport and no storage.

mod access;
pub mod environment;
mod id;
mod manifest;
mod message;
mod peer;
mod schema;
mod thing;
mod words;

pub use access::{Access, Grant, Level, Target};
pub use id::{PluginId, ThingRef};
pub use manifest::{Manifest, PROTOCOL, Use};
pub use message::{
    Act, Action, Caller, Change, Document, DocumentQuery, DocumentsPage, EventReport, Hello,
    LogLine, MetricReport, Seen, Trace, Update, Values, ValuesReport, Watch, Welcome, method,
};
pub use peer::{Failure, FailureCode, Handler, Peer, Request};
pub use schema::{Schema, Violation};
pub use thing::{ActionSpec, EventSpec, Picture, Property, Thing, WidgetSize, WidgetSpec};
pub use words::{ActionMeaning, Kind, Meaning, Tone};

use thiserror::Error;

/// Why a plugin or one of its things cannot be used, in words for the person who reads it.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ProtocolError {
    #[error("`{0}` is not a plugin name. It takes 2 to 32 small letters, digits and dashes")]
    PluginId(String),
    #[error("open-home.json cannot be read: {0}")]
    Manifest(String),
    #[error("the plugin speaks protocol {0}, and this Open Home speaks {PROTOCOL}")]
    Protocol(u32),
    #[error("the thing `{thing}` cannot be used: {reason}")]
    Thing { thing: String, reason: String },
}
