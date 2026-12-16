//! The change history of issues (`card_history`), which the query language reads for `WAS` and
//! `CHANGED`. Field changes are keyed by the field's slug; status and sprint changes by `status`
//! and `sprint` and the list they happened in.

use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

/// Shows a change in the issue's history (its activity). `field` is one of the things that are
/// not fields of the issue (`status`, `sprint`, `parent`, `attachment`, `list`); `from` and `to`
/// are what a person reads there.
pub async fn show(
    db: &mut PgConnection,
    card_id: Uuid,
    field: &str,
    from: Option<&str>,
    to: Option<&str>,
    by: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO card_activities (id, card_id, type, content, created_by, created_by_type)
         VALUES ($1, $2, 'update',
                 jsonb_build_object('changes', jsonb_build_array(jsonb_build_object(
                     'field', $3::text, 'system', true, 'from', $4::text, 'to', $5::text))),
                 $6, CASE WHEN $6::uuid IS NULL THEN 'system' ELSE 'user' END)",
    )
    .bind(Uuid::new_v4())
    .bind(card_id)
    .bind(field)
    .bind(from)
    .bind(to)
    .bind(by)
    .execute(db)
    .await?;
    Ok(())
}

/// The name of a status or sprint, as it is now.
async fn name_of(
    db: &mut PgConnection,
    field: &str,
    id: &Value,
) -> Result<Option<String>, sqlx::Error> {
    let Some(id) = id.as_str().and_then(|s| s.parse::<Uuid>().ok()) else {
        return Ok(None);
    };
    let sql = match field {
        "status" => "SELECT name FROM list_stages WHERE id = $1",
        _ => "SELECT name FROM sprints WHERE id = $1",
    };
    sqlx::query_scalar(sql).bind(id).fetch_optional(db).await
}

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
    .execute(&mut *db)
    .await?;
    // Status and sprint moves belong to a list; a field's change is shown by whoever saves it.
    if list_id.is_some() && matches!(field, "status" | "sprint") {
        let from = name_of(db, field, from).await?;
        let to = name_of(db, field, to).await?;
        show(db, card_id, field, from.as_deref(), to.as_deref(), by).await?;
    }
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
) -> Result<Vec<Uuid>, sqlx::Error> {
    let column = match field {
        "status" => "list_stage_id",
        _ => "sprint_id",
    };
    let sql = format!(
        "INSERT INTO card_history (id, card_id, field, list_id, from_value, to_value, changed_by)
         SELECT gen_random_uuid(), cl.card_id, $1, cl.list_id, to_jsonb($3::text), to_jsonb($4::text), $5
           FROM card_lists cl
          WHERE cl.list_id = $2 AND cl.{column} = $3
            AND (NOT $6 OR cl.list_stage_id IN (SELECT id FROM list_stages WHERE list_id = $2 AND NOT is_completed))
         RETURNING card_id"
    );
    let cards: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(field)
        .bind(list_id)
        .bind(from)
        .bind(to)
        .bind(by)
        .bind(only_open)
        .fetch_all(&mut *db)
        .await?;
    let from = Value::String(from.to_string());
    let to = to.map_or(Value::Null, |i| Value::String(i.to_string()));
    let from = name_of(db, field, &from).await?;
    let to = name_of(db, field, &to).await?;
    // As `system`: finishing a sprint must not fill the start page's feed with every issue.
    sqlx::query(
        "INSERT INTO card_activities (id, card_id, type, content, created_by, created_by_type)
         SELECT gen_random_uuid(), card, 'update',
                jsonb_build_object('changes', jsonb_build_array(jsonb_build_object(
                    'field', $2::text, 'system', true, 'from', $3::text, 'to', $4::text))),
                $5, 'system'
           FROM unnest($1::uuid[]) AS card",
    )
    .bind(&cards)
    .bind(field)
    .bind(from)
    .bind(to)
    .bind(by)
    .execute(db)
    .await?;
    Ok(cards)
}
