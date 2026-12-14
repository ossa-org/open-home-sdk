//! A plugin and a portal in one process.
#![cfg(unix)]

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use async_trait::async_trait;
use open_home_plugin::documents::{Archive, Documents, Model};
use open_home_plugin::protocol::{Act, Action, Failure, FailureCode, Property, Thing};
use open_home_plugin::testing::FakeHome;
use open_home_plugin::{App, Home};
use serde_json::{Value, json};

const MODEL: Model = Model {
    app: "switch",
    version: "1",
    steps: &[],
};

struct Switch {
    home: Home,
    reloads: AtomicU32,
    stops: AtomicU32,
}

#[async_trait]
impl App for Switch {
    async fn act(&self, act: Act) -> Result<Value, Failure> {
        match act.action {
            Action::Write { property, value } => {
                self.home
                    .set(&act.thing, [(property, value)].into())
                    .await?;
                Ok(Value::Null)
            }
            _ => Err(Failure::new(FailureCode::NotFound, "no such action")),
        }
    }

    async fn reload(&self) {
        self.reloads.fetch_add(1, Ordering::Relaxed);
    }

    async fn stop(&self) {
        self.stops.fetch_add(1, Ordering::Relaxed);
    }
}

async fn start() -> (FakeHome, Home, Arc<Switch>) {
    let (portal, home) = FakeHome::start("switch").await.expect("start");
    let app = Arc::new(Switch {
        home: home.clone(),
        reloads: AtomicU32::default(),
        stops: AtomicU32::default(),
    });
    (portal, home, app)
}

#[tokio::test]
async fn a_thing_changes_when_it_is_asked_to() {
    let (portal, home, app) = start().await;
    home.attach(app);
    let thing = Thing::new("a", "A").property("on", Property::on_off().writable(), false);
    home.put(&thing).await.expect("put");
    portal.act(&Act::write("a", "on", true)).await.expect("act");
    portal.settle().await.expect("settle");
    assert_eq!(portal.things()[0].values["on"], json!(true));
}

#[tokio::test]
async fn an_archive_is_imported_and_the_app_hears_of_it() {
    let (portal, home, app) = start().await;
    let documents = home.documents(MODEL).await.expect("documents");
    home.attach(app.clone());
    documents
        .put("names", "a", json!("old"))
        .await
        .expect("put");
    let archive = Archive::make(portal.documents(), "switch", "1")
        .await
        .expect("archive");
    documents
        .put("names", "a", json!("new"))
        .await
        .expect("put");
    portal.import(&archive).await.expect("import");
    assert_eq!(documents.get("names", "a").await, Ok(Some(json!("old"))));
    assert_eq!(app.reloads.load(Ordering::Relaxed), 1);

    let other = Archive::make(portal.documents(), "other", "1")
        .await
        .expect("archive");
    let refused = portal.import(&other).await.expect_err("refused");
    assert_eq!(refused.message, "this archive belongs to `other`");
}

#[tokio::test]
async fn documents_over_the_bus_keep_the_contract() {
    let (_portal, home, _) = start().await;
    let documents = home.documents(MODEL).await.expect("documents");
    documents.delete("meta", "schema").await.expect("empty");
    open_home_plugin::documents::contract::check(documents.as_ref()).await;
}

#[tokio::test]
async fn a_plugin_lets_go_before_it_ends() {
    let (portal, home, app) = start().await;
    home.attach(app.clone());
    portal.stop().await.expect("stop");
    assert_eq!(app.stops.load(Ordering::Relaxed), 1);
}
