//! The change history of issues (`card_history`), which the query language reads for `WAS` and
//! `CHANGED`. Field changes are keyed by the field's slug; status and sprint changes by `status`
//! and `sprint` and the list they happened in.

use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

/// Records one change. Empty values (`null`) are stored as SQL NULL.
pub async fn record(
    db: &mut PgConnection,
    card_id: Uuid,
    field: &str,
    list_id: Option<Uuid>,
    from: &Value,
    to: &Value,
    by: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    let opt = |v: &Value| (!v.is_null()).then(|| sqlx::types::Json(v.clone()));
    sqlx::query(
        "INSERT INTO card_history (id, card_id, field, list_id, from_value, to_value, changed_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(Uuid::new_v4())
    .bind(card_id)
    .bind(field)
    .bind(list_id)
    .bind(opt(from))
    .bind(opt(to))
    .bind(by)
    .execute(db)
    .await?;
    Ok(())
}

/// Records that every issue of `list_id` whose `column` (`list_stage_id` or `sprint_id`) is about
/// to change from `from` to `to` changed, before a bulk update moves them.
pub async fn record_bulk(
    db: &mut PgConnection,
    field: &'static str,
    list_id: Uuid,
    from: Uuid,
    to: Option<Uuid>,
    only_open: bool,
    by: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    let column = match field {
        "status" => "list_stage_id",
        _ => "sprint_id",
    };
    let sql = format!(
        "INSERT INTO card_history (id, card_id, field, list_id, from_value, to_value, changed_by)
         SELECT gen_random_uuid(), cl.card_id, $1, cl.list_id, to_jsonb($3::text), to_jsonb($4::text), $5
           FROM card_lists cl
          WHERE cl.list_id = $2 AND cl.{column} = $3
            AND (NOT $6 OR cl.list_stage_id IN (SELECT id FROM list_stages WHERE list_id = $2 AND NOT is_completed))"
    );
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(field)
        .bind(list_id)
        .bind(from)
        .bind(to)
        .bind(by)
        .bind(only_open)
        .execute(db)
        .await?;
    Ok(())
}
