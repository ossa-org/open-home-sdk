use std::path::Path;
use std::str::FromStr;
use std::sync::Once;
use std::time::Duration;

use async_trait::async_trait;
use percent_encoding::{AsciiSet, CONTROLS, utf8_percent_encode};
use serde_json::Value;
use sqlx::any::{AnyConnectOptions, AnyPoolOptions, AnyRow};
use sqlx::{AnyPool, Executor, Row};

use crate::{Change, Document, Documents, DocumentsError, check_names};

const CONNECTIONS: u32 = 8;
const PATIENCE: Duration = Duration::from_secs(10);
const PATH: &AsciiSet = &CONTROLS.add(b'%').add(b'?').add(b'#');
const TABLE: &str = "CREATE TABLE IF NOT EXISTS open_home_documents (
    owner TEXT NOT NULL,
    collection TEXT NOT NULL,
    key TEXT NOT NULL,
    body TEXT NOT NULL,
    PRIMARY KEY (owner, collection, key)
)";
const PUT: &str = "INSERT INTO open_home_documents (owner, collection, key, body)
    VALUES ($1, $2, $3, $4)
    ON CONFLICT (owner, collection, key) DO UPDATE SET body = excluded.body";
const DELETE: &str =
    "DELETE FROM open_home_documents WHERE owner = $1 AND collection = $2 AND key = $3";

static DRIVERS: Once = Once::new();

/// A SQLite or Postgres database that holds the documents of several owners.
#[derive(Debug, Clone)]
pub struct Database {
    pool: AnyPool,
}

impl Database {
    /// Opens a SQLite file, and creates it when it is missing. Only its owner can read it.
    pub async fn file(path: &Path) -> Result<Self, DocumentsError> {
        keep_private(path).map_err(failed)?;
        let path = path.to_string_lossy();
        let path = utf8_percent_encode(&path, PATH);
        Self::connect(&format!("sqlite:{path}?mode=rwc")).await
    }

    /// Connects to an address such as `postgres://user:password@host/database`.
    pub async fn connect(address: &str) -> Result<Self, DocumentsError> {
        DRIVERS.call_once(sqlx::any::install_default_drivers);
        let options = AnyConnectOptions::from_str(address).map_err(failed)?;
        let is_sqlite = address.starts_with("sqlite:");
        let pool = AnyPoolOptions::new()
            .max_connections(if address.contains(":memory:") {
                1
            } else {
                CONNECTIONS
            })
            .acquire_timeout(PATIENCE)
            .after_connect(move |connection, _| {
                Box::pin(async move {
                    if is_sqlite {
                        for setting in [
                            "PRAGMA busy_timeout = 5000",
                            "PRAGMA journal_mode = WAL",
                            "PRAGMA synchronous = NORMAL",
                        ] {
                            connection.execute(setting).await?;
                        }
                    }
                    Ok(())
                })
            })
            .connect_with(options)
            .await
            .map_err(failed)?;
        pool.execute(TABLE).await.map_err(failed)?;
        Ok(Self { pool })
    }

    /// The documents of one app. It cannot see those of another.
    pub fn of(&self, owner: &str) -> OwnedDocuments {
        OwnedDocuments {
            pool: self.pool.clone(),
            owner: owner.to_owned(),
        }
    }

    pub async fn close(&self) {
        self.pool.close().await;
    }
}

#[derive(Debug, Clone)]
pub struct OwnedDocuments {
    pool: AnyPool,
    owner: String,
}

impl OwnedDocuments {
    /// Makes `documents` the only ones there are, or changes nothing.
    pub async fn replace(&self, documents: Vec<Document>) -> Result<(), DocumentsError> {
        let changes: Vec<_> = documents.into_iter().map(Change::Put).collect();
        self.write(true, changes).await
    }

    async fn write(&self, clear: bool, changes: Vec<Change>) -> Result<(), DocumentsError> {
        check_names(&changes)?;
        let mut work = self.pool.begin().await.map_err(failed)?;
        if clear {
            sqlx::query("DELETE FROM open_home_documents WHERE owner = $1")
                .bind(&self.owner)
                .execute(&mut *work)
                .await
                .map_err(failed)?;
        }
        for change in changes {
            let query = match change {
                Change::Put(document) => sqlx::query(PUT)
                    .bind(&self.owner)
                    .bind(document.collection)
                    .bind(document.key)
                    .bind(document.value.to_string()),
                Change::Delete { collection, key } => sqlx::query(DELETE)
                    .bind(&self.owner)
                    .bind(collection)
                    .bind(key),
            };
            query.execute(&mut *work).await.map_err(failed)?;
        }
        work.commit().await.map_err(failed)
    }
}

#[async_trait]
impl Documents for OwnedDocuments {
    async fn get(&self, collection: &str, key: &str) -> Result<Option<Value>, DocumentsError> {
        sqlx::query(
            "SELECT body FROM open_home_documents
             WHERE owner = $1 AND collection = $2 AND key = $3",
        )
        .bind(&self.owner)
        .bind(collection)
        .bind(key)
        .fetch_optional(&self.pool)
        .await
        .map_err(failed)?
        .map(|row| parse(row.try_get("body").map_err(failed)?))
        .transpose()
    }

    async fn list(&self, collection: &str, prefix: &str) -> Result<Vec<Document>, DocumentsError> {
        let length = i64::try_from(prefix.chars().count()).map_err(failed)?;
        let rows = sqlx::query(
            "SELECT collection, key, body FROM open_home_documents
             WHERE owner = $1 AND collection = $2 AND substr(key, 1, CAST($3 AS INTEGER)) = $4",
        )
        .bind(&self.owner)
        .bind(collection)
        .bind(length)
        .bind(prefix)
        .fetch_all(&self.pool)
        .await
        .map_err(failed)?;
        sorted(rows)
    }

    async fn all(&self) -> Result<Vec<Document>, DocumentsError> {
        let rows =
            sqlx::query("SELECT collection, key, body FROM open_home_documents WHERE owner = $1")
                .bind(&self.owner)
                .fetch_all(&self.pool)
                .await
                .map_err(failed)?;
        sorted(rows)
    }

    async fn apply(&self, changes: Vec<Change>) -> Result<(), DocumentsError> {
        self.write(false, changes).await
    }
}

/// Databases sort text in different ways, so the order is made here.
fn sorted(rows: Vec<AnyRow>) -> Result<Vec<Document>, DocumentsError> {
    let mut documents = rows
        .into_iter()
        .map(|row| {
            Ok(Document {
                collection: row.try_get("collection").map_err(failed)?,
                key: row.try_get("key").map_err(failed)?,
                value: parse(row.try_get("body").map_err(failed)?)?,
            })
        })
        .collect::<Result<Vec<_>, DocumentsError>>()?;
    documents
        .sort_by(|left, right| (&left.collection, &left.key).cmp(&(&right.collection, &right.key)));
    Ok(documents)
}

fn parse(body: String) -> Result<Value, DocumentsError> {
    serde_json::from_str(&body).map_err(failed)
}

fn failed(error: impl std::fmt::Display) -> DocumentsError {
    DocumentsError::Database(error.to_string())
}

fn keep_private(path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let file = options.mode(0o600).open(path)?;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))
    }
    #[cfg(not(unix))]
    options.open(path).map(drop)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    async fn check(database: Database) {
        crate::contract::check(&database.of("one")).await;
        crate::contract::check(&database.of("two")).await;
        let one = database.of("one");
        let two = database.of("two").all().await.expect("all");
        one.replace(vec![Document {
            collection: "only".to_owned(),
            key: "one".to_owned(),
            value: json!(1),
        }])
        .await
        .expect("replace");
        assert_eq!(one.all().await.expect("all").len(), 1);
        assert_eq!(database.of("two").all().await.expect("all"), two);
        one.replace(Vec::new()).await.expect("clear");
        database.of("two").replace(Vec::new()).await.expect("clear");
    }

    #[tokio::test]
    async fn a_sqlite_file_keeps_the_contract() {
        let directory = tempfile::tempdir().expect("directory");
        let name = if cfg!(windows) {
            "a 100% odd# name.sqlite3"
        } else {
            "a 100% odd#? name.sqlite3"
        };
        let path = directory.path().join(name);
        check(Database::file(&path).await.expect("open")).await;
        assert!(path.exists());
    }

    /// Runs when `OPEN_HOME_TEST_POSTGRES` holds the address of an empty database.
    #[cfg(feature = "postgres")]
    #[tokio::test]
    async fn postgres_keeps_the_contract() {
        if let Ok(address) = std::env::var("OPEN_HOME_TEST_POSTGRES") {
            check(Database::connect(&address).await.expect("connect")).await;
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn nobody_else_can_read_the_file() {
        use std::os::unix::fs::PermissionsExt;
        let directory = tempfile::tempdir().expect("directory");
        let path = directory.path().join("app.sqlite3");
        Database::file(&path).await.expect("open");
        let mode = std::fs::metadata(&path).expect("file").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
