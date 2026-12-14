//! A portal for tests. It keeps what a plugin tells it and checks that it follows the rules.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use open_home_documents::{Archive, Documents, MemoryDocuments};
use open_home_protocol::{
    Act, DocumentQuery, DocumentsPage, EventReport, Failure, Handler, Hello, PROTOCOL, Peer,
    PluginId, Request, Thing, Update, ValuesReport, Welcome, method,
};
use serde_json::Value;

use crate::{Home, StartError};

const PATIENCE: Duration = Duration::from_secs(10);

#[derive(Default)]
struct Told {
    things: BTreeMap<String, Thing>,
    events: Vec<EventReport>,
}

#[derive(Default)]
struct Portal {
    told: Mutex<Told>,
    documents: MemoryDocuments,
}

/// The portal side of a connection inside one process.
#[derive(Clone)]
pub struct FakeHome {
    portal: Arc<Portal>,
    peer: Peer,
}

impl std::fmt::Debug for FakeHome {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("FakeHome").finish_non_exhaustive()
    }
}

impl FakeHome {
    /// Starts a portal and connects a plugin to it.
    pub async fn start(plugin: &str) -> Result<(Self, Home), StartError> {
        let (near, far) = tokio::io::duplex(64 * 1024);
        let portal = Arc::new(Portal::default());
        let peer = Peer::start(near, portal.clone());
        let home = Home::over(far, PluginId::parse(plugin)?, "0.0.0").await?;
        Ok((Self { portal, peer }, home))
    }

    pub fn things(&self) -> Vec<Thing> {
        self.portal.told().things.values().cloned().collect()
    }

    pub fn events(&self) -> Vec<EventReport> {
        self.portal.told().events.clone()
    }

    pub fn documents(&self) -> &MemoryDocuments {
        &self.portal.documents
    }

    pub async fn act(&self, act: &Act) -> Result<Value, Failure> {
        self.peer.ask(method::ACT, act, PATIENCE).await
    }

    pub async fn import(&self, archive: &Archive) -> Result<(), Failure> {
        self.peer
            .ask(method::ARCHIVE_IMPORT, archive, PATIENCE)
            .await
    }

    pub async fn stop(&self) -> Result<(), Failure> {
        self.peer.ask(method::STOP, &(), PATIENCE).await
    }

    /// Waits until the plugin has told everything it had to tell so far.
    pub async fn settle(&self) -> Result<(), Failure> {
        self.peer.ask(method::PING, &(), PATIENCE).await
    }
}

impl Portal {
    fn told(&self) -> MutexGuard<'_, Told> {
        self.told.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A word that is neither shared nor a plugin's own, which is most likely a typo.
fn unknown_word(thing: &Thing) -> Option<String> {
    let kinds = thing.is.iter();
    let properties = thing
        .properties
        .values()
        .filter_map(|one| one.means.as_ref());
    let actions = thing.actions.values().filter_map(|one| one.means.as_ref());
    kinds
        .map(|word| (word.is_well_formed(), word.to_string()))
        .chain(properties.map(|word| (word.is_well_formed(), word.to_string())))
        .chain(actions.map(|word| (word.is_well_formed(), word.to_string())))
        .find_map(|(is_well_formed, word)| (!is_well_formed).then_some(word))
}

/// Panics when a thing or one of its values is not what the plugin promised.
pub fn check(thing: &Thing) {
    if let Err(error) = thing.check() {
        panic!("{error}");
    }
    if let Some(word) = unknown_word(thing) {
        panic!(
            "`{}` uses the word `{word}`. A word of its own takes the form `plugin.word`",
            thing.id
        );
    }
    for (name, property) in &thing.properties {
        if let Some(means) = &property.means
            && !means.fits(&property.schema)
        {
            panic!(
                "`{name}` of `{}` cannot mean `{means}` with this schema",
                thing.id
            );
        }
    }
    for (name, value) in &thing.values {
        let Some(property) = thing.properties.get(name) else {
            panic!(
                "`{}` has a value for `{name}`, which is no property",
                thing.id
            );
        };
        if !value.is_null()
            && let Err(error) = property.schema.check(value)
        {
            panic!("`{name}` of `{}`: {error}", thing.id);
        }
    }
}

#[async_trait]
impl Handler for Portal {
    async fn ask(&self, request: Request) -> Result<Value, Failure> {
        let write = |value| serde_json::to_value(value).map_err(Failure::failed);
        match request.method.as_str() {
            method::HELLO => {
                let hello: Hello = request.read()?;
                write(serde_json::json!(Welcome {
                    protocol: PROTOCOL,
                    home: hello.plugin.to_string(),
                }))
            }
            method::WATCH => Ok(Value::Null),
            method::DOCUMENTS_GET => {
                let query: DocumentQuery = request.read()?;
                let found = self.documents.list(&query.collection, &query.key).await;
                let found = found.map_err(Failure::failed)?;
                let found = found.into_iter().find(|document| document.key == query.key);
                write(serde_json::json!(found))
            }
            method::DOCUMENTS_LIST => {
                let documents = match request.read()? {
                    Some(DocumentQuery { collection, key }) => {
                        self.documents.list(&collection, &key).await
                    }
                    None => self.documents.all().await,
                }
                .map_err(Failure::failed)?;
                write(serde_json::json!(DocumentsPage { documents }))
            }
            method::DOCUMENTS_APPLY => {
                let update: Update = request.read()?;
                let applied = self.documents.apply(update.changes).await;
                applied.map(|()| Value::Null).map_err(Failure::failed)
            }
            _ => Err(request.unknown()),
        }
    }

    async fn tell(&self, request: Request) {
        let mut told = self.told();
        match request.method.as_str() {
            method::THINGS_PUT => {
                let thing: Thing = request.read().expect("a thing");
                check(&thing);
                told.things.insert(thing.id.clone(), thing);
            }
            method::THINGS_REMOVE => {
                told.things
                    .remove(&request.read::<String>().expect("an id"));
            }
            method::PROPERTIES_SET => {
                let report: ValuesReport = request.read().expect("values");
                let thing = told.things.get_mut(&report.thing).expect("a known thing");
                thing.values.extend(report.values);
                check(thing);
            }
            method::EVENT_EMIT => told.events.push(request.read().expect("an event")),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use open_home_protocol::{Kind, Meaning, Property, Schema};

    use super::*;

    #[test]
    #[should_panic(expected = "uses the word `ligth`")]
    fn a_typo_in_a_word_is_found() {
        check(&Thing::new("a", "A").is(Kind::custom("ligth")));
    }

    #[test]
    #[should_panic(expected = "cannot mean `color`")]
    fn a_meaning_with_another_schema_is_found() {
        let property = Property::new(Schema::text()).means(Meaning::COLOR);
        check(&Thing::new("a", "A").property("color", property, "red"));
    }

    #[test]
    fn a_word_of_the_plugin_is_fine() {
        let property = Property::new(Schema::text()).means(Meaning::custom("hue.effect"));
        check(&Thing::new("a", "A").property("effect", property, "fire"));
    }
}
