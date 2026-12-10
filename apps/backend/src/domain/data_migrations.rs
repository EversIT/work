//! Changes to stored data that need the server's own code, not only SQL. They run once at start,
//! right after the schema migrations, each in one transaction under an advisory lock (so of several
//! instances starting together exactly one does the work), and are recorded in `data_migrations`.

use serde_json::Value;
use sqlx::{PgPool, Postgres, Transaction};

use crate::domain::rich;

/// Distinguishes this lock from any other advisory lock of the application.
const LOCK: i64 = 0x7761_726b_6461_7461; // "warkdata"

/// How many rows are read at a time, so a large table never has to fit in memory.
const BATCH: i64 = 500;

/// Runs the data migrations that have not run yet.
pub async fn run(db: &PgPool) -> Result<(), sqlx::Error> {
    let mut tx = db.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(LOCK)
        .execute(&mut *tx)
        .await?;
    if !done(&mut tx, RICH_TO_SLATE).await? {
        let n = rich_to_slate(&mut tx).await?;
        tracing::info!(converted = n, "converted rich text to the Plate format");
        sqlx::query("INSERT INTO data_migrations (name) VALUES ($1)")
            .bind(RICH_TO_SLATE)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await
}

async fn done(tx: &mut Transaction<'_, Postgres>, name: &str) -> Result<bool, sqlx::Error> {
    let row: Option<(String,)> = sqlx::query_as("SELECT name FROM data_migrations WHERE name = $1")
        .bind(name)
        .fetch_optional(&mut **tx)
        .await?;
    Ok(row.is_some())
}

const RICH_TO_SLATE: &str = "rich_to_slate";

/// Replaces every document of the earlier editor (`{"type": "doc"}`) found anywhere in the value.
/// Returns whether something changed.
fn convert(v: &mut Value) -> bool {
    match v {
        Value::Object(o) if o.get("type").and_then(Value::as_str) == Some("doc") => {
            *v = rich::from_prosemirror(v);
            true
        }
        // Every child is visited (no short-circuit): one value can hold several documents.
        Value::Object(o) => o.values_mut().map(convert).filter(|c| *c).count() > 0,
        Value::Array(a) => a.iter_mut().map(convert).filter(|c| *c).count() > 0,
        _ => false,
    }
}

/// The stored JSON that can hold documents: table, its key as text (for paging), the condition
/// that finds a row by that key (using the primary key's index), and the column.
const COLUMNS: [(&str, &str, &str, &str); 6] = [
    ("cards", "id::text", "id = $1::uuid", "data"),
    ("card_activities", "id::text", "id = $1::uuid", "content"),
    ("automation_steps", "id::text", "id = $1::uuid", "config"),
    ("pages", "id::text", "id = $1::uuid", "body"),
    (
        "page_versions",
        "page_id::text || ':' || lpad(version::text, 10, '0')",
        "page_id = split_part($1, ':', 1)::uuid AND version = split_part($1, ':', 2)::int",
        "body",
    ),
    ("page_comments", "id::text", "id = $1::uuid", "body"),
];

/// Converts all stored rich text to the Plate format and drops the live editing sessions, which
/// hold the earlier editor's structure; the next editor starts a new one from the converted text.
async fn rich_to_slate(tx: &mut Transaction<'_, Postgres>) -> Result<usize, sqlx::Error> {
    let mut converted = 0;
    for (table, key, by_key, column) in COLUMNS {
        let mut after = String::new();
        loop {
            // Only rows that can hold an old document: its JSON has `"type": "doc"` somewhere.
            // The names come from `COLUMNS` above, never from input.
            let rows: Vec<(String, Value)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
                "SELECT {key} AS k, {column} FROM {table}
                 WHERE {key} > $1 AND {column}::text LIKE '%\"type\": \"doc\"%'
                 ORDER BY 1 LIMIT $2"
            )))
            .bind(&after)
            .bind(BATCH)
            .fetch_all(&mut **tx)
            .await?;
            let Some((last, _)) = rows.last() else { break };
            after = last.clone();
            for (k, mut v) in rows {
                if convert(&mut v) {
                    sqlx::query(sqlx::AssertSqlSafe(format!(
                        "UPDATE {table} SET {column} = $2 WHERE {by_key}"
                    )))
                    .bind(&k)
                    .bind(sqlx::types::Json(&v))
                    .execute(&mut **tx)
                    .await?;
                    converted += 1;
                }
            }
        }
    }
    sqlx::query("TRUNCATE collab_docs, page_collab_docs")
        .execute(&mut **tx)
        .await?;
    Ok(converted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn finds_documents_anywhere_in_stored_json() {
        let doc = json!({"type": "doc", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "hi"}]}]});
        let mut v = json!({
            "description": doc,
            "title": "plain",
            "changes": [{"field": "notes", "from": doc, "to": "text"}],
            "content": {"content": doc}
        });
        assert!(convert(&mut v));
        let p = json!([{"type": "p", "children": [{"text": "hi"}]}]);
        assert_eq!(v["description"], p);
        assert_eq!(v["changes"][0]["from"], p);
        assert_eq!(v["content"]["content"], p);
        assert_eq!(v["title"], "plain");
        // Already converted: nothing to do.
        assert!(!convert(&mut v));
    }
}
