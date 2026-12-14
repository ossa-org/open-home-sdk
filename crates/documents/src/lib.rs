//! Where an app keeps its data, and how that data travels.
//!
//! [`Documents`] is the port. [`Database`] is the adapter for SQLite and Postgres, and inside Open
//! Home the plugin kit has one that goes over the bus. [`Archive`] works with any of them, so an
//! export of a standalone app and a backup of its plugin are the same file.

mod archive;
#[cfg(any(test, feature = "contract"))]
pub mod contract;
mod database;
mod memory;
mod model;

pub use archive::{Archive, EXTENSION};
pub use database::{Database, OwnedDocuments};
pub use memory::MemoryDocuments;
pub use model::{Model, Step, open};
pub use open_home_protocol::{Change, Document};

use async_trait::async_trait;
use serde_json::Value;
use thiserror::Error;

const NAME_BYTES: usize = 64;
const KEY_BYTES: usize = 512;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DocumentsError {
    #[error("the database failed: {0}")]
    Database(String),
    #[error("`{0}` is no name for a document")]
    Name(String),
    #[error("this file is no Open Home archive")]
    NotAnArchive,
    #[error("this archive belongs to `{0}`")]
    OtherApp(String),
    #[error(
        "this data was made by a newer version, with the schema {found}. This version knows {known}. Update the app first"
    )]
    Newer { found: u32, known: u32 },
    #[error("a document could not be brought up to date: {0}")]
    Upgrade(String),
}

/// JSON documents in named collections. All of them belong to one app.
#[async_trait]
pub trait Documents: Send + Sync {
    async fn get(&self, collection: &str, key: &str) -> Result<Option<Value>, DocumentsError>;
    /// The documents whose key starts with `prefix`, in the order of their keys.
    async fn list(&self, collection: &str, prefix: &str) -> Result<Vec<Document>, DocumentsError>;
    /// Every document of the app.
    async fn all(&self) -> Result<Vec<Document>, DocumentsError>;
    /// Applies all changes in their order, or none of them.
    async fn apply(&self, changes: Vec<Change>) -> Result<(), DocumentsError>;

    async fn put(&self, collection: &str, key: &str, value: Value) -> Result<(), DocumentsError> {
        self.apply(vec![Change::Put(Document {
            collection: collection.to_owned(),
            key: key.to_owned(),
            value,
        })])
        .await
    }

    async fn delete(&self, collection: &str, key: &str) -> Result<(), DocumentsError> {
        self.apply(vec![Change::Delete {
            collection: collection.to_owned(),
            key: key.to_owned(),
        }])
        .await
    }
}

/// Refuses names that some database could not keep as they are.
fn check_names(changes: &[Change]) -> Result<(), DocumentsError> {
    for change in changes {
        let (collection, key) = match change {
            Change::Put(document) => (&document.collection, &document.key),
            Change::Delete { collection, key } => (collection, key),
        };
        let fits = (1..=NAME_BYTES).contains(&collection.len())
            && (1..=KEY_BYTES).contains(&key.len())
            && !collection.contains(char::is_control)
            && !key.contains(char::is_control);
        if !fits {
            return Err(DocumentsError::Name(
                format!("{collection}/{key}").chars().take(80).collect(),
            ));
        }
    }
    Ok(())
}
