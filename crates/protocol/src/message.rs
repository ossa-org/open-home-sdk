use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Kind, Level, PluginId, Thing, ThingRef};

/// The names of the messages on the bus.
pub mod method {
    pub const HELLO: &str = "hello";
    pub const THINGS_PUT: &str = "things.put";
    pub const THINGS_REMOVE: &str = "things.remove";
    pub const PROPERTIES_SET: &str = "properties.set";
    pub const EVENT_EMIT: &str = "event.emit";
    pub const ACT: &str = "act";
    pub const WATCH: &str = "watch";
    pub const SEEN: &str = "seen";
    pub const DOCUMENTS_GET: &str = "documents.get";
    pub const DOCUMENTS_LIST: &str = "documents.list";
    pub const DOCUMENTS_APPLY: &str = "documents.apply";
    pub const ARCHIVE_IMPORT: &str = "archive.import";
    pub const METRIC: &str = "metric";
    pub const PING: &str = "ping";
    pub const STOP: &str = "stop";
}

/// The values of properties by their name.
pub type Values = BTreeMap<String, Value>;

/// The first message of a plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub protocol: u32,
    pub plugin: PluginId,
    pub version: String,
}

/// The answer to `hello`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Welcome {
    pub protocol: u32,
    pub home: String,
}

/// Where a chain of messages began and how long it is. It makes loops visible.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trace {
    pub id: String,
    pub hop: u8,
}

impl Trace {
    pub const HOPS: u8 = 16;

    /// The trace of a message that this one causes, unless the chain got too long.
    pub fn next(&self) -> Option<Self> {
        (self.hop < Self::HOPS).then(|| Self {
            id: self.id.clone(),
            hop: self.hop + 1,
        })
    }
}

/// What to do with a thing: write a property or call an action.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum Action {
    Write { property: String, value: Value },
    Call { action: String, input: Value },
}

impl Action {
    pub fn name(&self) -> &str {
        match self {
            Self::Write { property, .. } => property,
            Self::Call { action, .. } => action,
        }
    }
}

/// A request to a thing. Without `plugin` it is a thing of the one who is asked.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Act {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<PluginId>,
    pub thing: String,
    #[serde(rename = "do")]
    pub action: Action,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<Trace>,
}

impl Act {
    /// Asks a thing of this connection to change a property.
    pub fn write(thing: impl Into<String>, property: &str, value: impl Into<Value>) -> Self {
        Self::of(
            thing,
            Action::Write {
                property: property.to_owned(),
                value: value.into(),
            },
        )
    }

    /// Asks a thing of this connection to do something.
    pub fn call(thing: impl Into<String>, action: &str, input: impl Into<Value>) -> Self {
        Self::of(
            thing,
            Action::Call {
                action: action.to_owned(),
                input: input.into(),
            },
        )
    }

    /// Asks a thing of another plugin instead.
    pub fn at(mut self, plugin: PluginId) -> Self {
        self.plugin = Some(plugin);
        self
    }

    /// Says who asks and what led to it. The portal fills it in.
    pub fn on_behalf(mut self, by: Option<String>, trace: Option<Trace>) -> Self {
        self.by = by;
        self.trace = trace;
        self
    }

    fn of(thing: impl Into<String>, action: Action) -> Self {
        Self {
            plugin: None,
            thing: thing.into(),
            action,
            by: None,
            trace: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ValuesReport {
    pub thing: String,
    pub values: Values,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct EventReport {
    pub thing: String,
    pub event: String,
    #[serde(default)]
    pub data: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<Trace>,
}

impl EventReport {
    pub fn new(thing: impl Into<String>, event: &str) -> Self {
        Self {
            thing: thing.into(),
            event: event.to_owned(),
            data: Value::Null,
            trace: None,
        }
    }

    pub fn data(mut self, data: impl Into<Value>) -> Self {
        self.data = data.into();
        self
    }

    /// Names what led to it, so that a loop between plugins ends.
    pub fn because_of(mut self, cause: Option<Trace>) -> Self {
        self.trace = cause;
        self
    }
}

/// Asks for the things of others that carry this word, now and whenever they change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Watch {
    pub is: Kind,
}

/// What a watcher is told.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "what", rename_all = "lowercase")]
#[non_exhaustive]
pub enum Seen {
    Thing {
        plugin: PluginId,
        thing: Box<Thing>,
    },
    Gone {
        thing: ThingRef,
    },
    Event {
        plugin: PluginId,
        report: EventReport,
    },
    Missed {
        events: u64,
    },
}

/// A JSON document of an app.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub collection: String,
    pub key: String,
    pub value: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentQuery {
    pub collection: String,
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocumentsPage {
    pub documents: Vec<Document>,
}

/// One step of a batch that happens completely or not at all.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Change {
    Put(Document),
    Delete { collection: String, key: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Update {
    pub changes: Vec<Change>,
}

/// A line of a log. A plugin writes it to its standard error as JSON, so it also works when the
/// bus does not. Any other text there is kept as a line without a level.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogLine {
    pub level: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<String>,
}

/// A number a plugin measured. The name has to be in its manifest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MetricReport {
    pub name: String,
    pub value: f64,
}

/// Who looks at the view of a plugin, and what they may do there.
///
/// The portal works it out for each request and sends it in the header [`Caller::HEADER`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Caller {
    pub person: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub all: Option<Level>,
    #[serde(default)]
    pub things: BTreeMap<String, Level>,
}

impl Caller {
    pub const HEADER: &str = "x-open-home-caller";

    pub fn may(&self, thing: &str, level: Level) -> bool {
        self.all.max(self.things.get(thing).copied()) >= Some(level)
    }

    /// Whether they hold the level on the plugin as a whole.
    pub fn may_all(&self, level: Level) -> bool {
        self.all >= Some(level)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chain_of_messages_ends() {
        let mut trace = Trace {
            id: "t".to_owned(),
            hop: 0,
        };
        let mut steps = 0;
        while let Some(next) = trace.next() {
            trace = next;
            steps += 1;
        }
        assert_eq!(steps, Trace::HOPS);
    }

    #[test]
    fn a_caller_without_a_level_may_do_nothing() {
        let caller = Caller {
            things: BTreeMap::from([("a".to_owned(), Level::View)]),
            ..Caller::default()
        };
        assert!(caller.may("a", Level::View));
        assert!(!caller.may("a", Level::Control));
        assert!(!caller.may("b", Level::View));
        assert!(!caller.may_all(Level::View));
    }
}
