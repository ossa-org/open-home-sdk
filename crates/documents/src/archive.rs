use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::{META, SCHEMA};
use crate::{Change, Document, Documents, DocumentsError, Model};

const FORMAT: &str = "open-home-archive";
const FORMAT_VERSION: u32 = 1;

/// The ending of the file name of an archive.
pub const EXTENSION: &str = "openhome";

/// All documents of an app in one file. It can hold passwords, so it is a secret.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Archive {
    format: String,
    format_version: u32,
    pub app: String,
    pub app_version: String,
    pub schema: u32,
    pub made_at: String,
    pub documents: Vec<Document>,
}

impl Archive {
    /// Reads every document of an app. The app does not have to run.
    pub async fn make(
        documents: &dyn Documents,
        app: &str,
        app_version: &str,
    ) -> Result<Self, DocumentsError> {
        let (meta, documents): (Vec<_>, Vec<_>) = documents
            .all()
            .await?
            .into_iter()
            .partition(|document| document.collection == META);
        let schema = meta
            .iter()
            .find(|document| document.key == SCHEMA)
            .and_then(|document| document.value.as_u64())
            .and_then(|version| u32::try_from(version).ok())
            .unwrap_or(1);
        Ok(Self {
            format: FORMAT.to_owned(),
            format_version: FORMAT_VERSION,
            app: app.to_owned(),
            app_version: app_version.to_owned(),
            schema,
            made_at: jiff::Timestamp::now().to_string(),
            documents,
        })
    }

    pub fn write(&self) -> Result<Vec<u8>, DocumentsError> {
        serde_json::to_vec(self).map_err(|error| DocumentsError::Database(error.to_string()))
    }

    pub fn read(bytes: &[u8]) -> Result<Self, DocumentsError> {
        let head: Value =
            serde_json::from_slice(bytes).map_err(|_| DocumentsError::NotAnArchive)?;
        if head["format"] != FORMAT {
            return Err(DocumentsError::NotAnArchive);
        }
        if let Some(found) = head["formatVersion"].as_u64()
            && found > u64::from(FORMAT_VERSION)
        {
            return Err(DocumentsError::Newer {
                found: u32::try_from(found).unwrap_or(u32::MAX),
                known: FORMAT_VERSION,
            });
        }
        serde_json::from_value(head).map_err(|_| DocumentsError::NotAnArchive)
    }

    /// Adds the documents to those of an app and replaces the ones with the same key. It deletes
    /// nothing, and it happens completely or not at all.
    pub async fn import(
        self,
        documents: &dyn Documents,
        model: &Model,
    ) -> Result<(), DocumentsError> {
        if self.app != model.app {
            return Err(DocumentsError::OtherApp(self.app));
        }
        let mut changes: Vec<_> = model
            .upgrade(self.schema, self.documents)?
            .into_iter()
            .filter(|document| document.collection != META)
            .map(Change::Put)
            .collect();
        changes.push(model.stamp());
        documents.apply(changes).await
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{Database, MemoryDocuments, open};

    const MODEL: Model = Model {
        app: "open-robot",
        version: "1.0.0",
        steps: &[],
    };
    const NEXT: Model = Model {
        app: "open-robot",
        version: "2.0.0",
        steps: &[|documents| {
            Ok(documents
                .into_iter()
                .map(|mut document| {
                    document.value = json!([document.value]);
                    document
                })
                .collect())
        }],
    };

    async fn archive(documents: &dyn Documents) -> Vec<u8> {
        Archive::make(documents, MODEL.app, MODEL.version)
            .await
            .and_then(|archive| archive.write())
            .expect("archive")
    }

    async fn import(
        bytes: &[u8],
        into: &dyn Documents,
        model: &Model,
    ) -> Result<(), DocumentsError> {
        Archive::read(bytes)?.import(into, model).await
    }

    #[tokio::test]
    async fn data_comes_back_the_same_after_a_trip_through_another_host() {
        let directory = tempfile::tempdir().expect("directory");
        let desktop = Database::file(&directory.path().join("app.sqlite3"))
            .await
            .expect("open")
            .of("app");
        open(&desktop, &MODEL).await.expect("open");
        desktop
            .put("robots", "a", json!({ "name": "Ala" }))
            .await
            .expect("put");
        desktop
            .put("runs", "a:1", json!([[1, 2]]))
            .await
            .expect("put");

        let plugin = MemoryDocuments::default();
        open(&plugin, &MODEL).await.expect("open");
        import(&archive(&desktop).await, &plugin, &MODEL)
            .await
            .expect("there");
        let back = MemoryDocuments::default();
        import(&archive(&plugin).await, &back, &MODEL)
            .await
            .expect("and back");
        assert_eq!(back.all().await, desktop.all().await);
    }

    #[tokio::test]
    async fn an_import_keeps_what_the_archive_does_not_know() {
        let from = MemoryDocuments::default();
        from.put("robots", "a", json!("new")).await.expect("put");
        let into = MemoryDocuments::default();
        into.put("robots", "a", json!("old")).await.expect("put");
        into.put("robots", "b", json!("other")).await.expect("put");
        import(&archive(&from).await, &into, &MODEL)
            .await
            .expect("import");
        assert_eq!(into.get("robots", "a").await, Ok(Some(json!("new"))));
        assert_eq!(into.get("robots", "b").await, Ok(Some(json!("other"))));
    }

    #[tokio::test]
    async fn an_older_archive_is_brought_up_to_date() {
        let from = MemoryDocuments::default();
        open(&from, &MODEL).await.expect("open");
        from.put("robots", "a", json!(1)).await.expect("put");
        let into = MemoryDocuments::default();
        open(&into, &NEXT).await.expect("open");
        import(&archive(&from).await, &into, &NEXT)
            .await
            .expect("import");
        assert_eq!(into.get("robots", "a").await, Ok(Some(json!([1]))));
    }

    #[tokio::test]
    async fn a_file_that_does_not_belong_here_changes_nothing() {
        let into = MemoryDocuments::default();
        assert_eq!(
            import(b"version = 1", &into, &MODEL).await,
            Err(DocumentsError::NotAnArchive)
        );
        let other = Archive::make(&into, "open-hue", "1")
            .await
            .expect("archive");
        assert_eq!(
            other.import(&into, &MODEL).await,
            Err(DocumentsError::OtherApp("open-hue".to_owned()))
        );
        let from = MemoryDocuments::default();
        open(&from, &NEXT).await.expect("open");
        assert!(matches!(
            import(&archive(&from).await, &into, &MODEL).await,
            Err(DocumentsError::Newer { found: 2, known: 1 })
        ));
        assert!(into.all().await.expect("all").is_empty());
    }
}
