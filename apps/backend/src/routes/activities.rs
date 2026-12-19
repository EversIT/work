use axum::{
    extract::{Path, Query, State},
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::types::Json as SqlJson;
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use super::OkOut;
use crate::{
    error::{ApiError, ApiResult},
    security::auth::AuthUser,
    security::authz::{
        is_project_member, require_card_role, require_role, require_workspace_role,
        visible_cards_sql, Role,
    },
    services::events::{emit, Event},
    state::AppState,
    util::clamp_page,
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_activities, create_activity))
        .routes(routes!(activity_events))
        .routes(routes!(update_activity, delete_activity))
        .routes(routes!(workspace_activities))
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct ActivityOut {
    pub id: Uuid,
    pub card_id: Uuid,
    pub r#type: String,
    #[schema(value_type = Object)]
    pub content: SqlJson<Value>,
    pub created_by: Option<Uuid>,
    pub created_by_type: String,
    pub created_at: DateTime<Utc>,
}

const COLS: &str =
    "a.id, a.card_id, a.type, a.content, a.created_by, a.created_by_type, a.created_at";
const TYPES: &[&str] = &["comment", "email", "task", "call", "message", "meeting"];

fn bad(m: impl Into<String>) -> ApiError {
    ApiError::BadRequest(m.into())
}

#[derive(Deserialize)]
pub struct ListQuery {
    pub r#type: Option<String>,
}

#[utoipa::path(get, operation_id = "listCardActivities", path = "/cards/{id}/activities", tag = "activities",
    params(("id" = Uuid, Path), ("type" = Option<String>, Query)),
    responses((status = 200, body = Vec<ActivityOut>), (status = 404)), security(("bearer" = [])))]
async fn list_activities(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Query(q): Query<ListQuery>,
) -> ApiResult<Json<Vec<ActivityOut>>> {
    require_card_role(&s.db, user.id, id, Role::Viewer).await?;
    // The newest 1000, oldest first: a long history must not crowd out the latest comments.
    let sql = format!("SELECT * FROM (SELECT {COLS} FROM card_activities a WHERE a.card_id = $1 AND ($2::text IS NULL OR a.type = $2)
                       ORDER BY a.created_at DESC LIMIT 1000) recent ORDER BY created_at");
    Ok(Json(
        sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(id)
            .bind(q.r#type)
            .fetch_all(&s.db)
            .await?,
    ))
}

#[derive(Deserialize, ToSchema)]
pub struct ActivityBody {
    /// Chosen by the client, so it can show the entry before the server answers and recognise it
    /// in the live stream. Sending the same id again returns the existing entry.
    pub id: Option<Uuid>,
    /// `comment`, `email`, `task`, `call`, `message` or `meeting` (`update` entries are written by the system)
    pub r#type: String,
    #[schema(value_type = Object)]
    pub content: Value,
    /// Users to notify, for comments. Only members of the project are notified.
    pub mentions: Option<Vec<Uuid>>,
}

async fn check_content(s: &AppState, project_id: Uuid, ty: &str, content: &Value) -> ApiResult<()> {
    let obj = content
        .as_object()
        .ok_or_else(|| bad("content must be an object"))?;
    if content.to_string().len() > 64 * 1024 {
        return Err(bad("content too large"));
    }
    match ty {
        "comment" => {
            let ok = matches!(
                obj.get("content"),
                Some(Value::Array(_) | Value::Object(_) | Value::String(_))
            );
            if !ok {
                return Err(bad("comment needs `content`"));
            }
            if let Some(doc @ (Value::Array(_) | Value::Object(_))) = obj.get("content") {
                crate::domain::rich::validate_doc(doc).map_err(|e| bad(format!("comment: {e}")))?;
            }
            // On a service request: `true` is a reply the customer sees (and is mailed), anything
            // else an internal note.
            if obj.get("public").is_some_and(|v| !v.is_boolean()) {
                return Err(bad("public must be a boolean"));
            }
            // Who a customer's comment came from is written by the server alone, so nobody can
            // post in a customer's name.
            if obj.contains_key("author") || obj.contains_key("via") {
                return Err(bad("author and via are set by the server"));
            }
        }
        "task" => {
            let title_ok = obj
                .get("title")
                .and_then(Value::as_str)
                .is_some_and(|t| !t.trim().is_empty() && t.chars().count() <= 300);
            if !title_ok {
                return Err(bad("task needs a title (max 300 characters)"));
            }
            if let Some(st) = obj.get("status") {
                if !st
                    .as_str()
                    .is_some_and(|x| matches!(x, "pending" | "in_progress" | "completed"))
                {
                    return Err(bad("invalid task status"));
                }
            }
            if obj.get("isCompleted").is_some_and(|v| !v.is_boolean()) {
                return Err(bad("isCompleted must be a boolean"));
            }
            if let Some(d) = obj.get("dueAt") {
                if !d
                    .as_str()
                    .is_some_and(|x| DateTime::parse_from_rfc3339(x).is_ok())
                {
                    return Err(bad("dueAt must be an RFC 3339 timestamp"));
                }
            }
            if let Some(a) = obj.get("assignee") {
                let ids: Vec<Uuid> = a
                    .as_array()
                    .ok_or_else(|| bad("assignee must be a list"))?
                    .iter()
                    .map(|x| {
                        x.as_str()
                            .and_then(|x| Uuid::parse_str(x).ok())
                            .ok_or_else(|| bad("invalid assignee id"))
                    })
                    .collect::<ApiResult<_>>()?;
                for u in ids {
                    if !is_project_member(&s.db, project_id, u).await? {
                        return Err(bad("assignee is not a member of this project"));
                    }
                }
            }
        }
        "email" => {
            let ok = obj.get("body").and_then(Value::as_str).is_some()
                && obj.get("to").and_then(Value::as_str).is_some();
            if !ok {
                return Err(bad("email needs `to` and `body`"));
            }
        }
        _ => {}
    }
    Ok(())
}

#[utoipa::path(post, operation_id = "createCardActivity", path = "/cards/{id}/activities", tag = "activities",
    params(("id" = Uuid, Path)), request_body = ActivityBody,
    responses((status = 200, body = ActivityOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn create_activity(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<ActivityBody>,
) -> ApiResult<Json<ActivityOut>> {
    let scope = require_card_role(&s.db, user.id, id, Role::Member).await?;
    if !TYPES.contains(&b.r#type.as_str()) {
        return Err(bad("unknown activity type"));
    }
    check_content(&s, scope.project_id, &b.r#type, &b.content).await?;
    let aid = b.id.unwrap_or_else(Uuid::new_v4);
    let sql = format!("INSERT INTO card_activities AS a (id, card_id, type, content, created_by) VALUES ($1,$2,$3,$4,$5)
                       ON CONFLICT (id) DO NOTHING RETURNING {COLS}");
    let inserted: Option<ActivityOut> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(aid)
        .bind(id)
        .bind(&b.r#type)
        .bind(SqlJson(b.content))
        .bind(user.id)
        .fetch_optional(&s.db)
        .await?;
    let Some(row) = inserted else {
        // A retry of a request that went through: answer with what was stored. Anybody else's
        // entry under that id is not theirs to see.
        let sql = format!("SELECT {COLS} FROM card_activities a WHERE a.id = $1 AND a.card_id = $2 AND a.created_by = $3");
        let existing: Option<ActivityOut> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(aid)
            .bind(id)
            .bind(user.id)
            .fetch_optional(&s.db)
            .await?;
        return existing.map(Json).ok_or(ApiError::Conflict);
    };
    publish_activity(&s, "created", &row);
    if b.r#type == "comment" {
        // Only members of the project are told, at most 20.
        let wanted: Vec<Uuid> = b
            .mentions
            .unwrap_or_default()
            .into_iter()
            .take(20)
            .collect();
        let mentions: Vec<Uuid> = sqlx::query_as::<_, (Uuid,)>(
            "SELECT user_id FROM project_members WHERE project_id = $1 AND user_id = ANY($2)",
        )
        .bind(scope.project_id)
        .bind(&wanted)
        .fetch_all(&s.db)
        .await?
        .into_iter()
        .map(|r| r.0)
        .collect();
        emit(
            &s,
            Event::CommentCreated {
                card_id: id,
                workspace_id: scope.workspace_id,
                activity_id: aid,
                actor: Some(user.id),
                mentions,
                depth: 0,
            },
        );
    }
    Ok(Json(row))
}

#[derive(PartialEq)]
enum Change {
    Edit,
    Delete,
}

async fn writable_activity(
    s: &AppState,
    user: &AuthUser,
    activity_id: Uuid,
    change: Change,
) -> ApiResult<(Uuid, String, crate::security::authz::Scope)> {
    let row: Option<(Uuid, String, Option<Uuid>)> =
        sqlx::query_as("SELECT card_id, type, created_by FROM card_activities WHERE id = $1")
            .bind(activity_id)
            .fetch_optional(&s.db)
            .await?;
    let (card_id, ty, creator) = row.ok_or(ApiError::NotFound)?;
    let scope = require_card_role(&s.db, user.id, card_id, Role::Member).await?;
    if ty == "update" {
        return Err(ApiError::Forbidden);
    } // system history is immutable
    if creator != Some(user.id) {
        // What somebody said is theirs to reword, nobody else's. Project admins can take it away.
        if change == Change::Edit && ty == "comment" {
            return Err(ApiError::Forbidden);
        }
        require_role(&s.db, user.id, scope.project_id, Role::Admin)
            .await
            .map_err(|_| ApiError::Forbidden)?;
    }
    Ok((card_id, ty, scope))
}

#[derive(Deserialize, ToSchema)]
pub struct ActivityPatch {
    #[schema(value_type = Object)]
    pub content: Value,
}

#[utoipa::path(patch, operation_id = "updateActivity", path = "/activities/{id}", tag = "activities",
    params(("id" = Uuid, Path)), request_body = ActivityPatch,
    responses((status = 200, body = ActivityOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn update_activity(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<ActivityPatch>,
) -> ApiResult<Json<ActivityOut>> {
    let (card_id, ty, scope) = writable_activity(&s, &user, id, Change::Edit).await?;
    check_content(&s, scope.project_id, &ty, &b.content).await?;
    // An edit keeps who wrote it (a comment that came by mail or from the portal names them).
    let row: ActivityOut = sqlx::query_as(
        "UPDATE card_activities SET content = $2 || jsonb_strip_nulls(jsonb_build_object('author', content->'author', 'via', content->'via'))
          WHERE id = $1 RETURNING id, card_id, type, content, created_by, created_by_type, created_at",
    )
    .bind(id)
    .bind(SqlJson(b.content))
    .fetch_one(&s.db)
    .await?;
    publish_activity(&s, "updated", &row);
    if ty == "comment" {
        emit(
            &s,
            Event::CardChanged {
                card_id,
                workspace_id: scope.workspace_id,
                kind: "comment_updated",
                // What it says now: the comment may be edited or gone again before the run.
                detail: serde_json::json!({"activityId": id, "content": row.content.clone()}),
                actor: Some(user.id),
                depth: 0,
            },
        );
    }
    Ok(Json(row))
}

#[utoipa::path(delete, operation_id = "deleteActivity", path = "/activities/{id}", tag = "activities",
    params(("id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn delete_activity(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    let (card_id, ty, scope) = writable_activity(&s, &user, id, Change::Delete).await?;
    let gone: Option<(SqlJson<Value>,)> =
        sqlx::query_as("DELETE FROM card_activities WHERE id = $1 RETURNING content")
            .bind(id)
            .fetch_optional(&s.db)
            .await?;
    // Automations still get to say what the comment was.
    if let (Some((SqlJson(content),)), "comment") = (gone, ty.as_str()) {
        emit(
            &s,
            Event::CardChanged {
                card_id,
                workspace_id: scope.workspace_id,
                kind: "comment_deleted",
                detail: serde_json::json!({"activityId": id, "content": content}),
                actor: Some(user.id),
                depth: 0,
            },
        );
    }
    s.hub.publish(
        activity_room(card_id),
        serde_json::json!({"t": "deleted", "id": id}).to_string(),
    );
    Ok(Json(OkOut { ok: true }))
}

// ---- live ----------------------------------------------------------------------------------

/// The hub channel of one issue's activity. Derived on the server, like the editing rooms.
pub fn activity_room(card: Uuid) -> Uuid {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(format!("activities:{card}").as_bytes());
    Uuid::from_slice(&digest[..16]).expect("16 bytes")
}

/// Tells the issue's live readers about a created or changed entry: `{"t":"created"|"updated","activity":…}`.
pub fn publish_activity(s: &AppState, kind: &str, row: &ActivityOut) {
    s.hub.publish(
        activity_room(row.card_id),
        serde_json::json!({"t": kind, "activity": row}).to_string(),
    );
}

/// For entries written elsewhere (history, automations, links, MCP): readers reload the list.
pub fn publish_changed(s: &AppState, card: Uuid) {
    s.hub
        .publish(activity_room(card), r#"{"t":"changed"}"#.to_owned());
}

/// Live activity of an issue as server-sent events: `{"t":"created"|"updated","activity":…}`,
/// `{"t":"deleted","id":…}`, and `{"t":"changed"}` when the list should be reloaded (an entry
/// written elsewhere, or updates this reader missed).
#[utoipa::path(get, operation_id = "activityEvents", path = "/cards/{id}/activities/events", tag = "activities",
    params(("id" = Uuid, Path)),
    responses((status = 200, description = "text/event-stream"), (status = 404), (status = 429)), security(("bearer" = [])))]
async fn activity_events(
    State(s): State<AppState>,
    user: AuthUser,
    Path(card): Path<Uuid>,
) -> ApiResult<impl axum::response::IntoResponse> {
    require_card_role(&s.db, user.id, card, Role::Viewer).await?;
    let permit = s
        .hub
        .open_stream(user.id)
        .ok_or(ApiError::TooManyRequests)?;
    let db = s.db.clone();
    let allowed = move || {
        let db = db.clone();
        async move {
            crate::security::auth::still_valid(&db, &user).await
                && require_card_role(&db, user.id, card, Role::Viewer)
                    .await
                    .is_ok()
        }
    };
    let stream = crate::services::hub::live_stream(
        s.hub.clone(),
        activity_room(card),
        permit,
        r#"{"t":"changed"}"#,
        std::time::Duration::from_secs(10 * 60),
        allowed,
    );
    Ok((
        [
            (axum::http::header::CACHE_CONTROL, "no-store, no-transform"),
            (
                axum::http::HeaderName::from_static("x-accel-buffering"),
                "no",
            ),
        ],
        axum::response::sse::Sse::new(stream).keep_alive(axum::response::sse::KeepAlive::default()),
    ))
}

#[derive(Deserialize)]
pub struct WsQuery {
    pub r#type: Option<String>,
    pub assignee: Option<Uuid>,
    pub completed: Option<bool>,
    pub due_start: Option<DateTime<Utc>>,
    pub due_end: Option<DateTime<Utc>>,
    pub page: Option<i64>,
    pub limit: Option<i64>,
}

#[utoipa::path(get, operation_id = "listWorkspaceActivities", path = "/workspaces/{id}/activities", tag = "activities",
    params(("id" = Uuid, Path), ("type" = Option<String>, Query), ("assignee" = Option<Uuid>, Query), ("completed" = Option<bool>, Query),
           ("due_start" = Option<DateTime<Utc>>, Query), ("due_end" = Option<DateTime<Utc>>, Query), ("page" = Option<i64>, Query), ("limit" = Option<i64>, Query)),
    responses((status = 200, body = Vec<ActivityOut>), (status = 404)), security(("bearer" = [])))]
async fn workspace_activities(
    State(s): State<AppState>,
    user: AuthUser,
    Path(wid): Path<Uuid>,
    Query(q): Query<WsQuery>,
) -> ApiResult<Json<Vec<ActivityOut>>> {
    let project_id = require_workspace_role(&s.db, user.id, wid, Role::Viewer).await?;
    let role = require_role(&s.db, user.id, project_id, Role::Viewer).await?;
    let (page, limit) = clamp_page(q.page, q.limit)?;
    let vis = visible_cards_sql("c", 9, 10);
    let sql = format!(
        "SELECT {COLS} FROM card_activities a JOIN cards c ON c.id = a.card_id
         WHERE c.workspace_id = $1 AND c.deleted_at IS NULL AND a.type <> 'update'
           AND ($2::text IS NULL OR a.type = $2)
           AND ($3::text IS NULL OR a.content -> 'assignee' ? $3)
           AND ($4::boolean IS NULL OR COALESCE(work_try_boolean(a.content ->> 'isCompleted'), false) = $4)
           AND ($5::timestamptz IS NULL OR work_try_timestamptz(a.content ->> 'dueAt') >= $5)
           AND ($6::timestamptz IS NULL OR work_try_timestamptz(a.content ->> 'dueAt') <= $6)
           AND {vis}
         ORDER BY a.created_at DESC LIMIT $7 OFFSET $8"
    );
    let rows = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(wid)
        .bind(q.r#type)
        .bind(q.assignee.map(|u| u.to_string()))
        .bind(q.completed)
        .bind(q.due_start)
        .bind(q.due_end)
        .bind(limit)
        .bind((page - 1) * limit)
        .bind(role >= Role::Admin)
        .bind(user.id)
        .fetch_all(&s.db)
        .await?;
    Ok(Json(rows))
}
