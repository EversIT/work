//! Readable values for an automation's placeholders, next to the raw event: who did it, a link to
//! the issue, and what changed as text (names instead of ids). A webhook body can be written for its
//! target (a Discord embed, a Slack message) from these alone:
//!
//! * `{{trigger.actor.name}}`: who changed the issue ("Automation" when nobody did)
//! * `{{trigger.card.key}}`, `{{trigger.card.title}}`, `{{trigger.card.url}}`
//! * `{{trigger.change.field}}`, `{{trigger.change.from}}`, `{{trigger.change.to}}`: status and
//!   field changes, "–" for an empty value
//! * `{{trigger.comment.text}}`: a new comment as text
//! * `{{trigger.at}}`: when the run started (RFC 3339)

use chrono::Utc;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::state::AppState;

/// What an empty value reads as.
const EMPTY: &str = "–";
/// Room for a value in a chat message (Discord allows 1024 characters per embed field).
const MAX_VALUE: usize = 500;
const MAX_COMMENT: usize = 1000;

/// Adds the readable values to `ctx` (the event, with `card` already filled in).
pub(super) async fn enrich(
    s: &AppState,
    ctx: &mut Value,
    workspace_id: Uuid,
    card_id: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    ctx["at"] = json!(Utc::now().to_rfc3339());
    if let Some(key) = ctx["card"]["key"].as_str().map(str::to_owned) {
        ctx["card"]["url"] = json!(format!("{}/browse/{key}", s.config.frontend_url));
        let title = text_of(&ctx["card"]["data"]["title"]);
        ctx["card"]["title"] = json!(clip(&title, MAX_VALUE));
    }

    let actor = match ctx["actorId"]
        .as_str()
        .and_then(|a| Uuid::parse_str(a).ok())
    {
        Some(a) => Some(a),
        // A new issue: whoever created it.
        None if ctx["type"] == "card_created" => match card_id {
            Some(c) => {
                sqlx::query_as::<_, (Option<Uuid>,)>("SELECT created_by FROM cards WHERE id = $1")
                    .bind(c)
                    .fetch_optional(&s.db)
                    .await?
                    .and_then(|r| r.0)
            }
            None => None,
        },
        None => None,
    };
    let name = match actor {
        Some(a) => user_names(s, &[a]).await?.pop(),
        None => None,
    };
    ctx["actor"] = json!({"id": actor, "name": name.unwrap_or_else(|| "Automation".into())});

    match ctx["type"].as_str() {
        Some("stage_changed") => {
            let from = stage_name(s, &ctx["oldValue"]).await?;
            let to = stage_name(s, &ctx["newValue"]).await?;
            ctx["change"] = json!({"field": "Status", "from": from, "to": to});
        }
        Some("field_updated") => {
            let slug = ctx["field"].as_str().unwrap_or_default().to_owned();
            let field: Option<(String, String)> = sqlx::query_as(
                "SELECT name, type FROM fields WHERE workspace_id = $1 AND slug = $2 AND deleted_at IS NULL
                  ORDER BY card_type_id NULLS FIRST LIMIT 1",
            )
            .bind(workspace_id)
            .bind(&slug)
            .fetch_optional(&s.db)
            .await?;
            let (name, ty) = field.unwrap_or_else(|| (slug.clone(), "text".into()));
            let from = display(s, &ty, &ctx["oldValue"]).await?;
            let to = display(s, &ty, &ctx["newValue"]).await?;
            ctx["change"] = json!({"field": name, "from": from, "to": to});
        }
        Some("comment_created") => {
            let id = ctx["activityId"]
                .as_str()
                .and_then(|a| Uuid::parse_str(a).ok());
            let content: Option<(sqlx::types::Json<Value>,)> = match id {
                Some(id) => {
                    sqlx::query_as("SELECT content FROM card_activities WHERE id = $1")
                        .bind(id)
                        .fetch_optional(&s.db)
                        .await?
                }
                None => None,
            };
            let text = content
                .map(|c| {
                    let c = c.0;
                    text_of(c.get("content").unwrap_or(&c))
                })
                .unwrap_or_default();
            ctx["comment"] = json!({"text": or_empty(clip(&text, MAX_COMMENT))});
        }
        _ => {}
    }
    Ok(())
}

/// A value of a field of type `ty` as text: people and stages by name, documents as text.
async fn display(s: &AppState, ty: &str, v: &Value) -> Result<String, sqlx::Error> {
    let text = match (ty, v) {
        (_, Value::Null) => String::new(),
        ("user", _) => {
            let ids: Vec<Uuid> = values(v)
                .iter()
                .filter_map(|x| Uuid::parse_str(x).ok())
                .collect();
            user_names(s, &ids).await?.join(", ")
        }
        ("checkbox", Value::Bool(b)) => if *b { "✓" } else { "✗" }.to_owned(),
        _ => text_of(v),
    };
    Ok(or_empty(clip(&text, MAX_VALUE)))
}

async fn stage_name(s: &AppState, v: &Value) -> Result<String, sqlx::Error> {
    let Some(id) = v.as_str().and_then(|x| Uuid::parse_str(x).ok()) else {
        return Ok(EMPTY.into());
    };
    let row: Option<(String,)> = sqlx::query_as("SELECT name FROM list_stages WHERE id = $1")
        .bind(id)
        .fetch_optional(&s.db)
        .await?;
    Ok(row.map_or_else(|| EMPTY.into(), |r| r.0))
}

/// Full names in the order of `ids`; unknown people are left out.
async fn user_names(s: &AppState, ids: &[Uuid]) -> Result<Vec<String>, sqlx::Error> {
    let rows: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id, first_name || ' ' || last_name FROM users WHERE id = ANY($1)")
            .bind(ids)
            .fetch_all(&s.db)
            .await?;
    Ok(ids
        .iter()
        .filter_map(|id| rows.iter().find(|r| r.0 == *id).map(|r| r.1.clone()))
        .collect())
}

/// Strings of a value or a list of values.
fn values(v: &Value) -> Vec<String> {
    match v {
        Value::Array(a) => a.iter().map(scalar).collect(),
        other => vec![scalar(other)],
    }
}

fn scalar(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Text of any value: rich-text documents as Markdown, lists joined.
fn text_of(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Array(a) if a.iter().all(|x| !x.is_object()) => values(v).join(", "),
        Value::Array(_) | Value::Object(_) => crate::domain::rich::to_markdown(v).trim().to_owned(),
        other => other.to_string(),
    }
}

fn clip(s: &str, max: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= max {
        return s.to_owned();
    }
    let mut out: String = s.chars().take(max - 1).collect();
    out.push('…');
    out
}

fn or_empty(s: String) -> String {
    if s.is_empty() {
        EMPTY.into()
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_read_as_text() {
        assert_eq!(text_of(&json!(["a", "b"])), "a, b");
        assert_eq!(text_of(&json!(3)), "3");
        assert_eq!(text_of(&json!("x")), "x");
        assert_eq!(
            text_of(&json!([{"type": "p", "children": [{"text": "Hallo"}]}])),
            "Hallo"
        );
        assert_eq!(or_empty(String::new()), EMPTY);
        assert_eq!(clip("abcdef", 4), "abc…");
        assert_eq!(clip("  abc ", 4), "abc");
    }
}
