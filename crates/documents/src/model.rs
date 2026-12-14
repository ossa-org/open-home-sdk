use std::fmt;

use serde_json::Value;

use crate::{Change, Document, Documents, DocumentsError};

pub(crate) const META: &str = "meta";
pub(crate) const SCHEMA: &str = "schema";

/// Brings all documents from one schema version to the next.
pub type Step = fn(Vec<Document>) -> Result<Vec<Document>, String>;

/// What an app keeps. The version of the schema is the number of steps plus one, so a change of a
/// document is a new step at the end and nothing else.
#[derive(Clone, Copy)]
pub struct Model {
    pub app: &'static str,
    pub version: &'static str,
    pub steps: &'static [Step],
}

impl fmt::Debug for Model {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Model")
            .field("app", &self.app)
            .field("schema", &self.schema())
            .finish_non_exhaustive()
    }
}

impl Model {
    pub fn schema(&self) -> u32 {
        u32::try_from(self.steps.len()).unwrap_or(u32::MAX - 1) + 1
    }

    /// Runs the steps that documents of an older schema still need.
    pub(crate) fn upgrade(
        &self,
        from: u32,
        mut documents: Vec<Document>,
    ) -> Result<Vec<Document>, DocumentsError> {
        if from > self.schema() {
            return Err(DocumentsError::Newer {
                found: from,
                known: self.schema(),
            });
        }
        let done = usize::try_from(from.saturating_sub(1)).unwrap_or(usize::MAX);
        for step in self.steps.iter().skip(done) {
            documents = step(documents).map_err(DocumentsError::Upgrade)?;
        }
        Ok(documents)
    }

    pub(crate) fn stamp(&self) -> Change {
        Change::Put(Document {
            collection: META.to_owned(),
            key: SCHEMA.to_owned(),
            value: self.schema().into(),
        })
    }
}

/// Makes the documents fit this version of the app. An app calls it once, before anything else.
pub async fn open(documents: &dyn Documents, model: &Model) -> Result<(), DocumentsError> {
    let stored = documents
        .get(META, SCHEMA)
        .await?
        .as_ref()
        .and_then(Value::as_u64)
        .and_then(|version| u32::try_from(version).ok());
    let Some(stored) = stored else {
        return documents.apply(vec![model.stamp()]).await;
    };
    if stored == model.schema() {
        return Ok(());
    }
    let before: Vec<_> = documents
        .all()
        .await?
        .into_iter()
        .filter(|document| document.collection != META)
        .collect();
    let removals = before.iter().map(|document| Change::Delete {
        collection: document.collection.clone(),
        key: document.key.clone(),
    });
    let mut changes: Vec<_> = removals.collect();
    let after = model.upgrade(stored, before)?;
    changes.extend(after.into_iter().map(Change::Put));
    changes.push(model.stamp());
    documents.apply(changes).await
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::MemoryDocuments;

    const OLD: Model = Model {
        app: "app",
        version: "1",
        steps: &[],
    };
    const NEW: Model = Model {
        app: "app",
        version: "2",
        steps: &[|documents| {
            Ok(documents
                .into_iter()
                .map(|document| Document {
                    collection: "lamps".to_owned(),
                    value: json!({ "name": document.value }),
                    ..document
                })
                .collect())
        }],
    };

    #[tokio::test]
    async fn old_documents_are_brought_up_to_date_once() {
        let documents = MemoryDocuments::default();
        open(&documents, &OLD).await.expect("open");
        documents
            .put("lights", "a", json!("Desk"))
            .await
            .expect("put");
        for _ in 0..2 {
            open(&documents, &NEW).await.expect("open");
        }
        assert_eq!(documents.get("lights", "a").await, Ok(None));
        assert_eq!(
            documents.get("lamps", "a").await,
            Ok(Some(json!({ "name": "Desk" })))
        );
    }

    #[tokio::test]
    async fn an_older_app_leaves_newer_documents_alone() {
        let documents = MemoryDocuments::default();
        open(&documents, &NEW).await.expect("open");
        assert_eq!(
            open(&documents, &OLD).await,
            Err(DocumentsError::Newer { found: 2, known: 1 })
        );
    }
}
