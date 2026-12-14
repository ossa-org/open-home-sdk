//! What protocol 1 looks like on the wire. A plugin in somebody's home keeps speaking it, so a
//! line here is never changed. A new field or message gets a line of its own.

use std::fmt::Debug;

use open_home_protocol::{
    Act, Caller, EventReport, Grant, Hello, Manifest, MetricReport, Seen, Thing, Update,
    ValuesReport, Watch, Welcome, method,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

fn kept<T: Serialize + DeserializeOwned + Debug>(text: Value) {
    let read: T = serde_json::from_value(text.clone()).expect("readable");
    assert_eq!(serde_json::to_value(&read).expect("json"), text);
}

/// Adds a field nobody knows, as a newer side would.
fn newer<T: DeserializeOwned + PartialEq + Debug>(text: Value) {
    let known: T = serde_json::from_value(text.clone()).expect("readable");
    let mut more = text;
    more["fromTheFuture"] = json!({ "a": 1 });
    assert_eq!(serde_json::from_value::<T>(more).expect("readable"), known);
}

fn lamp() -> Value {
    json!({
        "id": "desk",
        "title": "Desk lamp",
        "area": "Study",
        "is": ["light"],
        "available": false,
        "picture": { "light": "/a.png", "dark": "/b.png" },
        "view": "/?lamp=desk",
        "properties": {
            "on": { "type": "boolean", "means": "on-off", "writable": true },
            "key": { "type": "string", "title": "Key", "secret": true, "level": "manage" },
            "power": { "type": "number", "unit": "W" }
        },
        "actions": {
            "blink": {
                "title": "Blink",
                "means": "start",
                "input": { "type": "number" },
                "level": "view",
                "ready": false
            }
        },
        "events": { "pressed": { "title": "Pressed", "data": { "type": "string" } } },
        "widgets": {
            "wheel": {
                "title": "Wheel",
                "description": "Colors",
                "view": "/wheel",
                "sizes": ["mini", "small", "wide", "large"],
                "config": { "type": "object" },
                "interactive": true
            }
        },
        "values": { "on": true }
    })
}

#[test]
fn messages_stay_as_they_are() {
    let trace = json!({ "id": "t", "hop": 2 });
    kept::<Hello>(json!({ "protocol": 1, "plugin": "hue", "version": "1.0.0" }));
    kept::<Welcome>(json!({ "protocol": 1, "home": "0.1.0" }));
    kept::<Thing>(lamp());
    kept::<ValuesReport>(json!({ "thing": "desk", "values": { "on": true } }));
    kept::<EventReport>(
        json!({ "thing": "desk", "event": "pressed", "data": "up", "trace": trace }),
    );
    kept::<Act>(json!({
        "plugin": "hue",
        "thing": "desk",
        "do": { "write": { "property": "on", "value": true } },
        "by": "Ala",
        "trace": trace
    }));
    kept::<Act>(json!({ "thing": "desk", "do": { "call": { "action": "blink", "input": 3 } } }));
    kept::<Watch>(json!({ "is": "light" }));
    kept::<Seen>(json!({ "what": "thing", "plugin": "hue", "thing": lamp() }));
    kept::<Seen>(json!({ "what": "gone", "thing": { "plugin": "hue", "thing": "desk" } }));
    kept::<Seen>(json!({
        "what": "event",
        "plugin": "hue",
        "report": { "thing": "desk", "event": "pressed", "data": null }
    }));
    kept::<Seen>(json!({ "what": "missed", "events": 3 }));
    kept::<Update>(json!({ "changes": [
        { "put": { "collection": "a", "key": "b", "value": 1 } },
        { "delete": { "collection": "a", "key": "c" } }
    ] }));
    kept::<MetricReport>(json!({ "name": "lamps", "value": 2.0 }));
    kept::<Caller>(json!({ "person": "Ala", "all": "view", "things": { "desk": "control" } }));
}

#[test]
fn grants_stay_as_they_are() {
    for target in [
        json!({ "on": "everything" }),
        json!({ "on": "plugin", "plugin": "hue" }),
        json!({ "on": "area", "area": "Study" }),
        json!({ "on": "is", "is": "light" }),
        json!({ "on": "thing", "plugin": "hue", "thing": "desk" }),
    ] {
        let mut grant = target;
        grant["level"] = "control".into();
        kept::<Grant>(grant);
    }
}

#[test]
fn a_field_from_a_newer_side_is_no_error() {
    newer::<Hello>(json!({ "protocol": 1, "plugin": "hue", "version": "1.0.0" }));
    newer::<Welcome>(json!({ "protocol": 1, "home": "0.1.0" }));
    newer::<Thing>(lamp());
    newer::<EventReport>(json!({ "thing": "desk", "event": "pressed" }));
    newer::<Act>(json!({ "thing": "desk", "do": { "call": { "action": "blink", "input": 3 } } }));
    let manifest = json!({
        "protocol": 1, "id": "hue", "name": "Hue", "version": "1.0.0", "run": "bin/hue",
        "uses": [{ "is": "light", "level": "control" }], "fromTheFuture": true
    });
    Manifest::parse(&manifest.to_string()).expect("manifest");
}

#[test]
fn the_names_of_messages_stay_as_they_are() {
    let names = [
        method::HELLO,
        method::THINGS_PUT,
        method::THINGS_REMOVE,
        method::PROPERTIES_SET,
        method::EVENT_EMIT,
        method::ACT,
        method::WATCH,
        method::SEEN,
        method::DOCUMENTS_GET,
        method::DOCUMENTS_LIST,
        method::DOCUMENTS_APPLY,
        method::ARCHIVE_IMPORT,
        method::METRIC,
        method::PING,
        method::STOP,
    ];
    assert_eq!(
        names.join(" "),
        "hello things.put things.remove properties.set event.emit act watch seen documents.get \
         documents.list documents.apply archive.import metric ping stop"
    );
}
