//! Readable values for an automation's placeholders, next to the raw event: who did it, a link to
//! the issue, and what changed as text (names instead of ids). A webhook body can be written for its
//! target (a Discord embed, a Slack message) from these alone:
//!
//! * `{{trigger.actor.name}}`: who changed the issue ("Automation" when nobody did)
//! * `{{trigger.card.key}}`, `{{trigger.card.title}}`, `{{trigger.card.url}}`
//! * `{{trigger.change.field}}`, `{{trigger.change.from}}`, `{{trigger.change.to}}`: status and
//!   field changes, "–" for an empty value
//! * `{{trigger.comment.text}}`: a new or edited comment as text, or what a deleted one said
//! * `{{trigger.file.name}}`: the file attached to or taken off the issue
//! * `{{trigger.at}}`: when the run started (RFC 3339)
//!
//! And the whole issue as it is now, named like Jira's smart values, as `{{issue.…}}` (the same as
//! `{{trigger.issue.…}}`; `{{issue}}` alone is the whole object):
//!
//! * `key`, `id`, `url`, `summary`, `description` (as text), `created`, `updated`, `duedate`,
//!   `startdate`, `labels`
//! * `status.name`, `status.done`, `issueType.name`, `priority.name`, `project.name`,
//!   `project.key`, `board.name`
//! * `assignee.displayName` (all of them, comma separated), `reporter.displayName`,
//!   `creator.displayName`
//! * `fields.<slug>`: every field of the issue as text, by its slug

use chrono::Utc;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::state::AppState;

/// What an empty value reads as.
const EMPTY: &str = "–";
/// Room for a value in a chat message (Discord allows 1024 characters per embed field).
const MAX_VALUE: usize = 500;
const MAX_COMMENT: usize = 1000;
const MAX_DESCRIPTION: usize = 2000;

/// Adds the readable values to `ctx` (the event, with `card` already filled in).
pub(super) async fn enrich(
    s: &AppState,
    ctx: &mut Value,
    workspace_id: Uuid,
    card_id: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    ctx["at"] = json!(Utc::now().to_rfc3339());
    if let Some(card) = card_id {
        if let Some(issue) = issue(s, card, workspace_id).await? {
            ctx["issue"] = issue;
        }
    }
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
        // An edit carries the new text (the comment may change again before the run).
        Some("comment_updated") if !ctx["content"].is_null() => {
            let c = ctx["content"].take();
            let text = text_of(c.get("content").unwrap_or(&c));
            ctx["comment"] = json!({"text": or_empty(clip(&text, MAX_COMMENT))});
        }
        Some("comment_created" | "comment_updated") => {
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
        // The comment is gone: the event carries what it said.
        Some("comment_deleted") => {
            let c = ctx["content"].take();
            let text = text_of(c.get("content").unwrap_or(&c));
            ctx["comment"] = json!({"text": or_empty(clip(&text, MAX_COMMENT))});
        }
        Some("attachment_added" | "attachment_removed") => {
            let name = clip(&text_of(&ctx["file"]["name"]), MAX_VALUE);
            ctx["file"]["name"] = json!(or_empty(name));
        }
        _ => {}
    }
    Ok(())
}

/// The issue as it is now, in readable values (see the module docs).
async fn issue(s: &AppState, card: Uuid, workspace_id: Uuid) -> Result<Option<Value>, sqlx::Error> {
    type Row = (
        sqlx::types::Json<Value>,
        Uuid,
        String,
        String,
        Option<Uuid>,
        chrono::DateTime<Utc>,
        chrono::DateTime<Utc>,
        String,
        String,
    );
    let row: Option<Row> = sqlx::query_as(
        "SELECT c.data, c.card_type_id, w.key_prefix || '-' || c.number, t.name, c.created_by,
                c.created_at, c.updated_at, p.name, w.key_prefix
           FROM cards c JOIN workspaces w ON w.id = c.workspace_id JOIN projects p ON p.id = w.project_id
           JOIN card_types t ON t.id = c.card_type_id
          WHERE c.id = $1 AND c.workspace_id = $2",
    )
    .bind(card)
    .bind(workspace_id)
    .fetch_optional(&s.db)
    .await?;
    let Some((data, type_id, key, type_name, creator, created, updated, project, project_key)) =
        row
    else {
        return Ok(None);
    };
    let data = data.0;
    let place: Option<(String, bool, String)> = sqlx::query_as(
        "SELECT st.name, st.is_completed, l.name FROM card_lists cl
           JOIN list_stages st ON st.id = cl.list_stage_id JOIN lists l ON l.id = cl.list_id
          WHERE cl.card_id = $1 ORDER BY cl.created_at LIMIT 1",
    )
    .bind(card)
    .fetch_optional(&s.db)
    .await?;
    // The issue's fields: its type's own before the workspace-wide ones of the same slug.
    let defs: Vec<(String, String, bool, bool, bool)> = sqlx::query_as(
        "SELECT slug, type, is_title, is_description, is_assignee FROM fields
          WHERE workspace_id = $1 AND deleted_at IS NULL AND (card_type_id IS NULL OR card_type_id = $2)
          ORDER BY card_type_id NULLS LAST, slug",
    )
    .bind(workspace_id)
    .bind(type_id)
    .fetch_all(&s.db)
    .await?;
    let mut fields = serde_json::Map::new();
    let (mut summary, mut description, mut assignee) = (None, None, None);
    for (slug, ty, is_title, is_description, is_assignee) in defs {
        if fields.contains_key(&slug) {
            continue;
        }
        let v = data.get(&slug).unwrap_or(&Value::Null);
        let text = if is_description || ty == "rich" {
            or_empty(clip(&text_of(v), MAX_DESCRIPTION))
        } else {
            display(s, &ty, v).await?
        };
        if is_title && summary.is_none() {
            summary = Some(text.clone());
        }
        if is_description && description.is_none() {
            description = Some(text.clone());
        }
        if is_assignee && assignee.is_none() {
            assignee = Some(text.clone());
        }
        fields.insert(slug, json!(text));
    }
    let field = |slug: &str| fields.get(slug).cloned().unwrap_or_else(|| json!(EMPTY));
    let person = |v: Option<String>| json!({ "displayName": v.unwrap_or_else(|| EMPTY.into()) });
    let creator_name = match creator {
        Some(c) => user_names(s, &[c]).await?.pop(),
        None => None,
    };
    let title = summary.unwrap_or_else(|| or_empty(clip(&text_of(&data["title"]), MAX_VALUE)));
    Ok(Some(json!({
        "id": card,
        "key": key,
        "url": format!("{}/browse/{key}", s.config.frontend_url),
        "summary": title,
        "description": description.unwrap_or_else(|| EMPTY.into()),
        "issueType": {"name": type_name},
        "status": {
            "name": place.as_ref().map_or(EMPTY, |p| p.0.as_str()),
            "done": place.as_ref().is_some_and(|p| p.1),
        },
        "board": {"name": place.as_ref().map_or(EMPTY, |p| p.2.as_str())},
        "priority": {"name": field("priority")},
        "assignee": person(assignee),
        "reporter": {"displayName": field("reporter")},
        "creator": person(creator_name),
        "labels": field("labels"),
        "duedate": field("due_at"),
        "startdate": field("starts_at"),
        "created": created.to_rfc3339(),
        "updated": updated.to_rfc3339(),
        "project": {"name": project, "key": project_key},
        "fields": fields,
    })))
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
