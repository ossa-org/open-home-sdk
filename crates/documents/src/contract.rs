//! What every adapter of [`Documents`] has to do. Run it against a new one that is still empty.

use serde_json::json;

use crate::{Change, Document, Documents};

fn put(collection: &str, key: &str, value: serde_json::Value) -> Change {
    Change::Put(Document {
        collection: collection.to_owned(),
        key: key.to_owned(),
        value,
    })
}

/// Panics at the first promise that is broken.
pub async fn check(documents: &dyn Documents) {
    assert!(documents.all().await.expect("all").is_empty());
    assert_eq!(documents.get("a", "missing").await, Ok(None));

    let rich = json!({ "text": "zażółć 🏠 'quoted' \"twice\" %_", "n": 1.5, "list": [1, null, true], "big": 9_007_199_254_740_993_i64 });
    documents.put("a", "rich", rich.clone()).await.expect("put");
    assert_eq!(documents.get("a", "rich").await, Ok(Some(rich)));
    documents.put("a", "rich", json!(null)).await.expect("put");
    assert_eq!(documents.get("a", "rich").await, Ok(Some(json!(null))));
    documents.delete("a", "rich").await.expect("delete");
    documents.delete("a", "rich").await.expect("delete twice");
    assert_eq!(documents.get("a", "rich").await, Ok(None));

    documents
        .apply(vec![
            put("runs", "b:2", json!(2)),
            put("runs", "a:1", json!(1)),
            put("runs", "a:%", json!("percent")),
            put("runs", "A:1", json!("capital")),
            put("runs", "a", json!("short")),
            put("rooms", "a:1", json!("other")),
        ])
        .await
        .expect("batch");
    let keys = |found: Vec<Document>| found.into_iter().map(|one| one.key).collect::<Vec<_>>();
    assert_eq!(
        keys(documents.list("runs", "a:").await.expect("list")),
        ["a:%", "a:1"]
    );
    assert_eq!(
        keys(documents.list("runs", "").await.expect("list")),
        ["A:1", "a", "a:%", "a:1", "b:2"]
    );
    assert_eq!(documents.all().await.expect("all").len(), 6);

    let broken = documents
        .apply(vec![
            put("runs", "b:2", json!(0)),
            put("runs", "", json!(0)),
        ])
        .await;
    assert!(broken.is_err(), "a document needs a key");
    assert_eq!(documents.get("runs", "b:2").await, Ok(Some(json!(2))));

    documents
        .apply(vec![
            put("runs", "b:2", json!(3)),
            Change::Delete {
                collection: "runs".to_owned(),
                key: "b:2".to_owned(),
            },
            put("runs", "b:2", json!(4)),
        ])
        .await
        .expect("in order");
    assert_eq!(documents.get("runs", "b:2").await, Ok(Some(json!(4))));
}
