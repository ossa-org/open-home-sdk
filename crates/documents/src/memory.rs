use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use serde_json::Value;

use crate::{Change, Document, Documents, DocumentsError, check_names};

type Kept = BTreeMap<(String, String), Value>;

/// Documents that are gone with the process. For tests and previews.
#[derive(Debug, Default)]
pub struct MemoryDocuments(Mutex<Kept>);

impl MemoryDocuments {
    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn pick(&self, wanted: impl Fn(&str, &str) -> bool) -> Vec<Document> {
        self.kept()
            .iter()
            .filter(|((collection, key), _)| wanted(collection, key))
            .map(|((collection, key), value)| Document {
                collection: collection.clone(),
                key: key.clone(),
                value: value.clone(),
            })
            .collect()
    }
}

#[async_trait]
impl Documents for MemoryDocuments {
    async fn get(&self, collection: &str, key: &str) -> Result<Option<Value>, DocumentsError> {
        Ok(self
            .kept()
            .get(&(collection.to_owned(), key.to_owned()))
            .cloned())
    }

    async fn list(&self, collection: &str, prefix: &str) -> Result<Vec<Document>, DocumentsError> {
        Ok(self.pick(|name, key| name == collection && key.starts_with(prefix)))
    }

    async fn all(&self) -> Result<Vec<Document>, DocumentsError> {
        Ok(self.pick(|_, _| true))
    }

    async fn apply(&self, changes: Vec<Change>) -> Result<(), DocumentsError> {
        check_names(&changes)?;
        let mut kept = self.kept();
        for change in changes {
            match change {
                Change::Put(document) => {
                    kept.insert((document.collection, document.key), document.value);
                }
                Change::Delete { collection, key } => {
                    kept.remove(&(collection, key));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn keeps_the_contract() {
        crate::contract::check(&MemoryDocuments::default()).await;
    }
}
