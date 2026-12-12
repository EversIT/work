//! Bringing a board over from another tool (Trello, Jira, Microsoft To Do, a spreadsheet): the
//! page reads the export and sends it here in one shape; this makes the statuses that are missing
//! and the issues with their descriptions, labels, due dates, checklists and comments.

use std::collections::HashMap;

use axum::{
    extract::{Path, State},
    Json,
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use super::{
    card_types::fields_for_card_type,
    cards::{create_card_in_list, CreateCardBody},
};
use crate::{
    error::{ApiError, ApiResult},
    security::auth::AuthUser,
    security::authz::{require_list_role, Role},
    services::events::MAX_DEPTH,
    state::AppState,
};

const MAX_CARDS: usize = 5_000;
const MAX_STATUSES: usize = 50;

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(import_board))
}

fn bad(m: impl Into<String>) -> ApiError {
    ApiError::BadRequest(m.into())
}

#[derive(Deserialize, ToSchema)]
pub struct ImportStatus {
    pub name: String,
    /// Issues in it are done.
    #[serde(default)]
    pub done: bool,
}

#[derive(Deserialize, ToSchema)]
pub struct ImportItem {
    pub text: String,
    #[serde(default)]
    pub done: bool,
    pub due_date: Option<NaiveDate>,
}

#[derive(Deserialize, ToSchema)]
pub struct ImportChecklist {
    pub title: String,
    #[serde(default)]
    pub items: Vec<ImportItem>,
}

#[derive(Deserialize, ToSchema)]
pub struct ImportComment {
    /// Who wrote it in the other tool (people are not matched; the name is kept with the text).
    pub author: Option<String>,
    /// The text as a rich text document.
    #[schema(value_type = Vec<Object>)]
    pub content: Value,
    pub created_at: Option<DateTime<Utc>>,
}

#[derive(Deserialize, ToSchema)]
pub struct ImportCard {
    pub title: String,
    /// The description as a rich text document.
    #[schema(value_type = Option<Vec<Object>>)]
    pub description: Option<Value>,
    /// The name of its status; the first status when left out or unknown.
    pub status: Option<String>,
    #[serde(default)]
    pub labels: Vec<String>,
    pub due_date: Option<NaiveDate>,
    pub created_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub checklists: Vec<ImportChecklist>,
    #[serde(default)]
    pub comments: Vec<ImportComment>,
}

#[derive(Deserialize, ToSchema)]
pub struct BoardImportBody {
    /// The statuses of the other tool, in order; those the board lacks are added.
    #[serde(default)]
    pub statuses: Vec<ImportStatus>,
    pub cards: Vec<ImportCard>,
    /// A board that was just made for this: its statuses become exactly those brought over, in
    /// their order (only while it has no issues yet).
    #[serde(default)]
    pub replace_statuses: bool,
}

#[derive(Serialize, ToSchema)]
pub struct BoardImportResult {
    pub cards: usize,
    pub statuses_added: usize,
    pub checklists: usize,
    pub comments: usize,
}

/// A comment brought over: the original author's name in front of the text, as people are not
/// matched to accounts here.
fn comment_doc(author: Option<&str>, content: &Value) -> Value {
    let mut blocks = match content {
        Value::Array(b) => b.clone(),
        _ => vec![],
    };
    if let Some(name) = author.map(str::trim).filter(|n| !n.is_empty()) {
        blocks.insert(
            0,
            json!({"type": "p", "children": [{"text": format!("{name}:"), "bold": true}]}),
        );
    }
    Value::Array(blocks)
}

/// Brings issues over into the board, for its administrators.
#[utoipa::path(post, operation_id = "importBoard", path = "/lists/{id}/import", tag = "lists",
    params(("id" = Uuid, Path)), request_body = BoardImportBody,
    responses((status = 200, body = BoardImportResult), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn import_board(
    State(s): State<AppState>,
    user: AuthUser,
    Path(list_id): Path<Uuid>,
    Json(b): Json<BoardImportBody>,
) -> ApiResult<Json<BoardImportResult>> {
    let scope = require_list_role(&s.db, user.id, list_id, Role::Admin).await?;
    if b.cards.len() > MAX_CARDS {
        return Err(bad(format!("at most {MAX_CARDS} issues at once")));
    }
    if b.statuses.len() > MAX_STATUSES {
        return Err(bad(format!("at most {MAX_STATUSES} statuses")));
    }

    let names: Vec<String> = b
        .statuses
        .iter()
        .map(|st| st.name.trim().to_lowercase())
        .filter(|n| !n.is_empty())
        .collect();
    let empty: bool =
        sqlx::query_scalar("SELECT NOT EXISTS (SELECT 1 FROM card_lists WHERE list_id = $1)")
            .bind(list_id)
            .fetch_one(&s.db)
            .await?;
    let replace = b.replace_statuses && empty && !names.is_empty();
    if replace {
        sqlx::query("DELETE FROM list_stages WHERE list_id = $1 AND NOT (lower(name) = ANY($2))")
            .bind(list_id)
            .bind(&names)
            .execute(&s.db)
            .await?;
    }

    // Statuses: matched by name (case aside); new ones go before the first done status, done ones
    // at the end.
    let existing: Vec<(Uuid, String, bool, i32)> = sqlx::query_as(
        "SELECT id, name, is_completed, sort_order FROM list_stages WHERE list_id = $1 ORDER BY sort_order",
    )
    .bind(list_id)
    .fetch_all(&s.db)
    .await?;
    let mut by_name: HashMap<String, Uuid> = existing
        .iter()
        .map(|(id, n, _, _)| (n.to_lowercase(), *id))
        .collect();
    let mut added = 0;
    for st in &b.statuses {
        let name = st.name.trim();
        if name.is_empty()
            || name.chars().count() > 100
            || by_name.contains_key(&name.to_lowercase())
        {
            continue;
        }
        let id = Uuid::new_v4();
        let max = existing.iter().map(|e| e.3).max().unwrap_or(0) + 100 * (added as i32 + 1);
        sqlx::query(
            "INSERT INTO list_stages (id, list_id, name, is_completed, sort_order) VALUES ($1,$2,$3,$4,$5)",
        )
        .bind(id)
        .bind(list_id)
        .bind(name)
        .bind(st.done)
        .bind(max)
        .execute(&s.db)
        .await?;
        by_name.insert(name.to_lowercase(), id);
        added += 1;
    }
    if replace {
        // Exactly the order of the other tool; done ones are marked as it said.
        for (i, st) in b.statuses.iter().enumerate() {
            sqlx::query(
                "UPDATE list_stages SET sort_order = $3, is_completed = $4 WHERE list_id = $1 AND lower(name) = $2",
            )
            .bind(list_id)
            .bind(st.name.trim().to_lowercase())
            .bind((i as i32 + 1) * 100)
            .bind(st.done)
            .execute(&s.db)
            .await?;
        }
    } else if added > 0 {
        // Done statuses last, the rest in the order they came.
        let order: Vec<Uuid> = {
            let rows: Vec<(Uuid, bool)> = sqlx::query_as(
                "SELECT id, is_completed FROM list_stages WHERE list_id = $1 ORDER BY sort_order",
            )
            .bind(list_id)
            .fetch_all(&s.db)
            .await?;
            let (done, open): (Vec<_>, Vec<_>) = rows.into_iter().partition(|r| r.1);
            open.into_iter().chain(done).map(|r| r.0).collect()
        };
        for (i, id) in order.iter().enumerate() {
            sqlx::query("UPDATE list_stages SET sort_order = $2 WHERE id = $1")
                .bind(id)
                .bind((i as i32 + 1) * 100)
                .execute(&s.db)
                .await?;
        }
    }

    // Where the values go: the board's default issue type and its fields.
    let (ct,): (Option<Uuid>,) =
        sqlx::query_as("SELECT default_card_type_id FROM lists WHERE id = $1")
            .bind(list_id)
            .fetch_one(&s.db)
            .await?;
    let ct = ct.ok_or_else(|| bad("the board has no default issue type"))?;
    let fields = fields_for_card_type(&s.db, scope.workspace_id, ct).await?;
    let title = fields
        .iter()
        .find(|f| f.is_title)
        .map(|f| f.slug.clone())
        .ok_or_else(|| bad("the issue type has no title field"))?;
    let description = fields
        .iter()
        .find(|f| f.is_description && f.r#type == "rich")
        .map(|f| f.slug.clone());
    let labels = fields
        .iter()
        .find(|f| f.r#type == "label")
        .map(|f| f.slug.clone());
    let due = fields
        .iter()
        .find(|f| f.r#type == "date" && (f.slug == "due_at" || f.slug.contains("due")))
        .map(|f| f.slug.clone());

    let mut result = BoardImportResult {
        cards: 0,
        statuses_added: added,
        checklists: 0,
        comments: 0,
    };
    for card in b.cards {
        let name = card.title.trim();
        if name.is_empty() {
            continue;
        }
        let mut data = Map::new();
        data.insert(
            title.clone(),
            json!(name.chars().take(255).collect::<String>()),
        );
        if let (Some(slug), Some(doc)) = (&description, card.description.filter(|d| d.is_array())) {
            data.insert(slug.clone(), doc);
        }
        if let Some(slug) = &labels {
            let l: Vec<String> = card
                .labels
                .iter()
                .map(|l| l.trim().to_owned())
                .filter(|l| !l.is_empty() && l.chars().count() <= 100)
                .take(50)
                .collect();
            if !l.is_empty() {
                data.insert(slug.clone(), json!(l));
            }
        }
        if let (Some(slug), Some(d)) = (&due, card.due_date) {
            data.insert(slug.clone(), json!(d.to_string()));
        }
        let stage = card
            .status
            .as_deref()
            .and_then(|n| by_name.get(&n.trim().to_lowercase()).copied());
        // `MAX_DEPTH`: no automation runs for issues brought over (a hundred "new issue" messages).
        let made = create_card_in_list(
            &s,
            list_id,
            &scope,
            CreateCardBody {
                card_type_id: Some(ct),
                data,
                stage_id: stage,
                parent_id: None,
            },
            Some(user.id),
            false,
            MAX_DEPTH,
        )
        .await?;
        if let Some(at) = card.created_at {
            sqlx::query("UPDATE cards SET created_at = $2 WHERE id = $1")
                .bind(made.id)
                .bind(at)
                .execute(&s.db)
                .await?;
        }
        for (n, list) in card.checklists.iter().enumerate().take(50) {
            let lid = Uuid::new_v4();
            let t: String = list.title.trim().chars().take(200).collect();
            sqlx::query(
                "INSERT INTO checklists (id, card_id, title, sort_order, created_by) VALUES ($1,$2,$3,$4,$5)",
            )
            .bind(lid)
            .bind(made.id)
            .bind(if t.is_empty() { "Checklist".to_owned() } else { t })
            .bind((n as i32 + 1) * 100)
            .bind(user.id)
            .execute(&s.db)
            .await?;
            for (m, item) in list.items.iter().enumerate().take(500) {
                let text: String = item.text.trim().chars().take(1000).collect();
                if text.is_empty() {
                    continue;
                }
                sqlx::query(
                    "INSERT INTO checklist_items (id, checklist_id, text, done, done_at, due_date, sort_order, created_by)
                     VALUES ($1,$2,$3,$4,CASE WHEN $4 THEN now() END,$5,$6,$7)",
                )
                .bind(Uuid::new_v4())
                .bind(lid)
                .bind(text)
                .bind(item.done)
                .bind(item.due_date)
                .bind((m as i32 + 1) * 100)
                .bind(user.id)
                .execute(&s.db)
                .await?;
            }
            result.checklists += 1;
        }
        for c in card.comments.iter().take(1_000) {
            sqlx::query(
                "INSERT INTO card_activities (id, card_id, type, content, created_by, created_at)
                 VALUES ($1,$2,'comment',$3,$4,COALESCE($5, now()))",
            )
            .bind(Uuid::new_v4())
            .bind(made.id)
            .bind(json!({"content": comment_doc(c.author.as_deref(), &c.content), "files": []}))
            .bind(user.id)
            .bind(c.created_at)
            .execute(&s.db)
            .await?;
            result.comments += 1;
        }
        result.cards += 1;
    }
    Ok(Json(result))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_keep_their_author() {
        let doc = comment_doc(
            Some("Ada"),
            &json!([{"type": "p", "children": [{"text": "hi"}]}]),
        );
        assert_eq!(doc[0]["children"][0]["text"], "Ada:");
        assert_eq!(doc[1]["children"][0]["text"], "hi");
        assert_eq!(comment_doc(None, &json!("x")), json!([]));
    }
}
