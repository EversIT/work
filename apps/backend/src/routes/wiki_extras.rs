//! Comments, attachments and labels of wiki pages.
//!
//! * Comments are rich text on a passage of a page (or on the whole page), with one level of
//!   replies; a thread can be resolved and opened again. Writing needs edit access to
//!   the space (`member`), reading what the page needs. Mentions notify project members who can
//!   read the page, never anyone else, so a mention cannot reveal a restricted page.
//! * Attachments link files of the project to a page; the file itself is uploaded through
//!   `/projects/{id}/files`. Only the uploader (or an admin) can attach a file, so nobody can make
//!   someone else's file readable through a page of their own.
//! * Labels are lower-case words; the wiki search can filter by them.

use axum::{
    extract::{Path, State},
    response::sse::{KeepAlive, Sse},
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use super::OkOut;
use crate::{
    domain::rich,
    error::{ApiError, ApiResult},
    security::auth::{still_valid, AuthUser},
    security::authz::{require_page_role, Role},
    services::{hub::live_stream, notify},
    state::AppState,
};

const MAX_COMMENTS: i64 = 1_000;
const MAX_MENTIONS: usize = 20;
const MAX_LABELS: usize = 50;

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_comments, create_comment))
        .routes(routes!(update_comment, delete_comment))
        .routes(routes!(resolve_comment))
        .routes(routes!(comment_events))
        .routes(routes!(list_attachments, add_attachment))
        .routes(routes!(remove_attachment))
        .routes(routes!(get_labels, put_labels))
}

/// The hub channel of one page's comments.
pub(crate) fn comments_room(page: Uuid) -> Uuid {
    let digest = Sha256::digest(format!("page-comments:{page}").as_bytes());
    Uuid::from_slice(&digest[..16]).expect("16 bytes")
}

fn changed(s: &AppState, page: Uuid) {
    s.hub
        .publish(comments_room(page), r#"{"t":"changed"}"#.to_owned());
}

// ---- comments ------------------------------------------------------------------------------

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct PageCommentOut {
    pub id: Uuid,
    pub page_id: Uuid,
    /// The comment this one answers.
    pub parent_id: Option<Uuid>,
    pub author_id: Option<Uuid>,
    pub author_name: Option<String>,
    /// Rich text; `null` for a deleted comment that is kept for its replies.
    #[schema(value_type = Option<Vec<Object>>)]
    pub body: Option<sqlx::types::Json<Value>>,
    pub deleted: bool,
    /// The text of the page the thread is about; `null`: the whole page.
    pub quote: Option<String>,
    /// Which match of `quote` in the page's text it is, 0 for the first.
    pub occurrence: i32,
    /// The thread is done (only top-level comments are resolved).
    pub resolved: bool,
    pub resolved_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

const MAX_QUOTE: usize = 2_000;

/// The comments of a page, oldest first. Deleted comments only appear while they have replies.
#[utoipa::path(get, operation_id = "listWikiPageComments", path = "/pages/{id}/comments", tag = "wiki",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<PageCommentOut>), (status = 404)), security(("bearer" = [])))]
async fn list_comments(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<PageCommentOut>>> {
    require_page_role(&s.db, user.id, id, Role::Viewer).await?;
    let rows = sqlx::query_as(
        "SELECT c.id, c.page_id, c.parent_id, c.author_id,
                u.first_name || ' ' || u.last_name AS author_name,
                CASE WHEN c.deleted_at IS NULL THEN c.body END AS body,
                c.deleted_at IS NOT NULL AS deleted, c.quote, c.occurrence,
                c.resolved_at IS NOT NULL AS resolved, c.resolved_at, c.created_at, c.updated_at
           FROM page_comments c LEFT JOIN users u ON u.id = c.author_id
          WHERE c.page_id = $1
            AND (c.deleted_at IS NULL OR EXISTS (
                    SELECT 1 FROM page_comments r WHERE r.parent_id = c.id AND r.deleted_at IS NULL))
          ORDER BY c.created_at
          LIMIT $2",
    )
    .bind(id)
    .bind(MAX_COMMENTS)
    .fetch_all(&s.db)
    .await?;
    Ok(Json(rows))
}

#[derive(Deserialize, ToSchema)]
pub struct CommentBody {
    /// Chosen by the client, so a retried request does not post twice.
    pub id: Option<Uuid>,
    /// Answer to this comment (a top-level comment of the same page).
    pub parent_id: Option<Uuid>,
    #[schema(value_type = Vec<Object>)]
    pub body: Value,
    /// People mentioned in the text; only those who can read the page are told.
    pub mentions: Option<Vec<Uuid>>,
    /// The passage of the page a new thread is about (not for replies); without it, the page.
    #[serde(default)]
    pub quote: Option<String>,
    /// Which match of `quote` in the page's text, 0 for the first.
    #[serde(default)]
    pub occurrence: Option<i32>,
}

#[utoipa::path(post, operation_id = "createWikiPageComment", path = "/pages/{id}/comments", tag = "wiki",
    params(("id" = Uuid, Path)), request_body = CommentBody,
    responses((status = 200, body = PageCommentOut), (status = 400), (status = 403), (status = 404), (status = 409)), security(("bearer" = [])))]
async fn create_comment(
    State(s): State<AppState>,
    user: AuthUser,
    Path(page): Path<Uuid>,
    Json(b): Json<CommentBody>,
) -> ApiResult<Json<PageCommentOut>> {
    create_comment_for(&s, user.id, page, b).await.map(Json)
}

pub(crate) async fn create_comment_for(
    s: &AppState,
    user_id: Uuid,
    page: Uuid,
    b: CommentBody,
) -> ApiResult<PageCommentOut> {
    require_page_role(&s.db, user_id, page, Role::Member).await?;
    rich::validate_doc(&b.body).map_err(|e| ApiError::BadRequest(format!("body: {e}")))?;
    let quote = match b.quote.as_deref() {
        None => None,
        Some(_) if b.parent_id.is_some() => {
            return Err(ApiError::BadRequest("a reply has no quote".into()))
        }
        Some(q) if q.trim().is_empty() || q.chars().count() > MAX_QUOTE => {
            return Err(ApiError::BadRequest(format!(
                "quote must have 1 to {MAX_QUOTE} characters"
            )))
        }
        Some(q) => Some(q.to_owned()),
    };
    let occurrence = b.occurrence.unwrap_or(0);
    if !(0..=100_000).contains(&occurrence) {
        return Err(ApiError::BadRequest("occurrence is out of range".into()));
    }
    if let Some(parent) = b.parent_id {
        let ok: Option<(Uuid,)> = sqlx::query_as(
            "SELECT id FROM page_comments WHERE id = $1 AND page_id = $2 AND parent_id IS NULL AND deleted_at IS NULL",
        )
        .bind(parent)
        .bind(page)
        .fetch_optional(&s.db)
        .await?;
        ok.ok_or_else(|| ApiError::BadRequest("parent_id is not a comment of this page".into()))?;
    }
    let id = b.id.unwrap_or_else(Uuid::new_v4);
    let inserted = sqlx::query(
        "INSERT INTO page_comments (id, page_id, parent_id, author_id, body, quote, occurrence)
         VALUES ($1,$2,$3,$4,$5,$6,$7) ON CONFLICT (id) DO NOTHING",
    )
    .bind(id)
    .bind(page)
    .bind(b.parent_id)
    .bind(user_id)
    .bind(&b.body)
    .bind(&quote)
    .bind(occurrence)
    .execute(&s.db)
    .await?
    .rows_affected();
    let row = comment(s, id).await?;
    if inserted == 0 {
        // A retry of the same post returns it; an id taken by something else is a conflict.
        return if row.author_id == Some(user_id) && row.page_id == page {
            Ok(row)
        } else {
            Err(ApiError::Conflict)
        };
    }
    changed(s, page);

    let wanted: Vec<Uuid> = b
        .mentions
        .unwrap_or_default()
        .into_iter()
        .filter(|u| *u != user_id)
        .take(MAX_MENTIONS)
        .collect();
    if !wanted.is_empty() {
        let (title, workspace, actor): (String, Uuid, String) = sqlx::query_as(
            "SELECT p.title, ws.workspace_id, (SELECT first_name || ' ' || last_name FROM users WHERE id = $2)
               FROM pages p JOIN wiki_spaces ws ON ws.id = p.space_id WHERE p.id = $1",
        )
        .bind(page)
        .bind(user_id)
        .fetch_one(&s.db)
        .await?;
        for who in wanted {
            // Only people who can read the page; anyone else is skipped without a word.
            if require_page_role(&s.db, who, page, Role::Viewer)
                .await
                .is_ok()
            {
                notify::create_for_page(
                    s,
                    who,
                    workspace,
                    "mention",
                    format!("{actor} mentioned you on \"{title}\""),
                    page,
                )
                .await?;
            }
        }
    }
    Ok(row)
}

async fn comment(s: &AppState, id: Uuid) -> ApiResult<PageCommentOut> {
    Ok(sqlx::query_as(
        "SELECT c.id, c.page_id, c.parent_id, c.author_id,
                u.first_name || ' ' || u.last_name AS author_name,
                CASE WHEN c.deleted_at IS NULL THEN c.body END AS body,
                c.deleted_at IS NOT NULL AS deleted, c.quote, c.occurrence,
                c.resolved_at IS NOT NULL AS resolved, c.resolved_at, c.created_at, c.updated_at
           FROM page_comments c LEFT JOIN users u ON u.id = c.author_id WHERE c.id = $1",
    )
    .bind(id)
    .fetch_one(&s.db)
    .await?)
}

/// The page of a comment that is not deleted, and its author.
async fn comment_page(s: &AppState, id: Uuid) -> ApiResult<(Uuid, Option<Uuid>)> {
    let row: Option<(Uuid, Option<Uuid>)> = sqlx::query_as(
        "SELECT page_id, author_id FROM page_comments WHERE id = $1 AND deleted_at IS NULL",
    )
    .bind(id)
    .fetch_optional(&s.db)
    .await?;
    row.ok_or(ApiError::NotFound)
}

#[derive(Deserialize, ToSchema)]
pub struct CommentPatch {
    #[schema(value_type = Vec<Object>)]
    pub body: Value,
}

/// Changes a comment; only its author can.
#[utoipa::path(patch, operation_id = "updateWikiPageComment", path = "/page-comments/{id}", tag = "wiki",
    params(("id" = Uuid, Path)), request_body = CommentPatch,
    responses((status = 200, body = PageCommentOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn update_comment(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<CommentPatch>,
) -> ApiResult<Json<PageCommentOut>> {
    let (page, author) = comment_page(&s, id).await?;
    require_page_role(&s.db, user.id, page, Role::Member).await?;
    if author != Some(user.id) {
        return Err(ApiError::Forbidden);
    }
    rich::validate_doc(&b.body).map_err(|e| ApiError::BadRequest(format!("body: {e}")))?;
    sqlx::query("UPDATE page_comments SET body = $2, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(&b.body)
        .execute(&s.db)
        .await?;
    changed(&s, page);
    Ok(Json(comment(&s, id).await?))
}

/// Deletes a comment: its author, or an admin of the space.
#[utoipa::path(delete, operation_id = "deleteWikiPageComment", path = "/page-comments/{id}", tag = "wiki",
    params(("id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn delete_comment(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    let (page, author) = comment_page(&s, id).await?;
    let scope = require_page_role(&s.db, user.id, page, Role::Viewer).await?;
    if author != Some(user.id) && scope.role < Role::Admin {
        return Err(ApiError::Forbidden);
    }
    sqlx::query("UPDATE page_comments SET deleted_at = now() WHERE id = $1")
        .bind(id)
        .execute(&s.db)
        .await?;
    changed(&s, page);
    Ok(Json(OkOut { ok: true }))
}

#[derive(Deserialize, ToSchema)]
pub struct ResolveBody {
    /// `true` marks the thread done, `false` opens it again.
    pub resolved: bool,
}

/// Resolves a thread or opens it again: anyone who may comment on the page.
#[utoipa::path(post, operation_id = "resolveWikiPageComment", path = "/page-comments/{id}/resolve", tag = "wiki",
    params(("id" = Uuid, Path)), request_body = ResolveBody,
    responses((status = 200, body = PageCommentOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn resolve_comment(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<ResolveBody>,
) -> ApiResult<Json<PageCommentOut>> {
    let (page, _) = comment_page(&s, id).await?;
    require_page_role(&s.db, user.id, page, Role::Member).await?;
    let done = sqlx::query(
        "UPDATE page_comments
            SET resolved_at = CASE WHEN $2 THEN coalesce(resolved_at, now()) END,
                resolved_by = CASE WHEN $2 THEN coalesce(resolved_by, $3) END
          WHERE id = $1 AND parent_id IS NULL",
    )
    .bind(id)
    .bind(b.resolved)
    .bind(user.id)
    .execute(&s.db)
    .await?
    .rows_affected();
    if done == 0 {
        return Err(ApiError::BadRequest(
            "only a thread's first comment is resolved".into(),
        ));
    }
    changed(&s, page);
    Ok(Json(comment(&s, id).await?))
}

/// `{"t":"changed"}` whenever a comment of the page was posted, changed or deleted.
#[utoipa::path(get, operation_id = "wikiPageCommentEvents", path = "/pages/{id}/comments/events", tag = "wiki",
    params(("id" = Uuid, Path)), responses((status = 200, description = "text/event-stream"), (status = 404), (status = 429)), security(("bearer" = [])))]
async fn comment_events(
    State(s): State<AppState>,
    user: AuthUser,
    Path(page): Path<Uuid>,
) -> ApiResult<impl axum::response::IntoResponse> {
    require_page_role(&s.db, user.id, page, Role::Viewer).await?;
    let permit = s
        .hub
        .open_stream(user.id)
        .ok_or(ApiError::TooManyRequests)?;
    let db = s.db.clone();
    let allowed = move || {
        let db = db.clone();
        async move {
            still_valid(&db, &user).await
                && require_page_role(&db, user.id, page, Role::Viewer)
                    .await
                    .is_ok()
        }
    };
    let stream = live_stream(
        s.hub.clone(),
        comments_room(page),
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
        Sse::new(stream).keep_alive(KeepAlive::default()),
    ))
}

// ---- attachments ---------------------------------------------------------------------------

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct AttachmentOut {
    /// The file's id, for `/files/{id}`.
    pub id: Uuid,
    pub name: String,
    pub content_type: String,
    pub size: i64,
    pub added_by: Option<Uuid>,
    pub added_at: DateTime<Utc>,
}

#[utoipa::path(get, operation_id = "listWikiPageAttachments", path = "/pages/{id}/attachments", tag = "wiki",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<AttachmentOut>), (status = 404)), security(("bearer" = [])))]
async fn list_attachments(
    State(s): State<AppState>,
    user: AuthUser,
    Path(page): Path<Uuid>,
) -> ApiResult<Json<Vec<AttachmentOut>>> {
    require_page_role(&s.db, user.id, page, Role::Viewer).await?;
    let rows = sqlx::query_as(
        "SELECT f.id, f.name, f.content_type, f.size, a.added_by, a.added_at
           FROM page_attachments a JOIN files f ON f.id = a.file_id
          WHERE a.page_id = $1 AND NOT a.inline ORDER BY a.added_at, f.name",
    )
    .bind(page)
    .fetch_all(&s.db)
    .await?;
    Ok(Json(rows))
}

#[derive(Deserialize, ToSchema)]
pub struct AttachBody {
    /// A file uploaded to the page's project (`POST /projects/{id}/files`).
    pub file_id: Uuid,
    /// The file is a picture or diagram in a wiki page's text: its readers may see it, but it is
    /// not listed as an attachment. Issues ignore this.
    #[serde(default)]
    pub inline: bool,
}

#[utoipa::path(post, operation_id = "addWikiPageAttachment", path = "/pages/{id}/attachments", tag = "wiki",
    params(("id" = Uuid, Path)), request_body = AttachBody,
    responses((status = 200, body = AttachmentOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn add_attachment(
    State(s): State<AppState>,
    user: AuthUser,
    Path(page): Path<Uuid>,
    Json(b): Json<AttachBody>,
) -> ApiResult<Json<AttachmentOut>> {
    let scope = require_page_role(&s.db, user.id, page, Role::Member).await?;
    let file: Option<(Uuid, Option<Uuid>)> =
        sqlx::query_as("SELECT project_id, created_by FROM files WHERE id = $1")
            .bind(b.file_id)
            .fetch_optional(&s.db)
            .await?;
    let (project, uploader) =
        file.ok_or_else(|| ApiError::BadRequest("file_id is not a file of this project".into()))?;
    if project != scope.project_id {
        return Err(ApiError::BadRequest(
            "file_id is not a file of this project".into(),
        ));
    }
    if uploader != Some(user.id) && scope.role < Role::Admin {
        return Err(ApiError::Forbidden);
    }
    sqlx::query(
        "INSERT INTO page_attachments (page_id, file_id, added_by, inline)
         VALUES ($1,$2,$3,$4) ON CONFLICT DO NOTHING",
    )
    .bind(page)
    .bind(b.file_id)
    .bind(user.id)
    .bind(b.inline)
    .execute(&s.db)
    .await?;
    let row = sqlx::query_as(
        "SELECT f.id, f.name, f.content_type, f.size, a.added_by, a.added_at
           FROM page_attachments a JOIN files f ON f.id = a.file_id
          WHERE a.page_id = $1 AND a.file_id = $2",
    )
    .bind(page)
    .bind(b.file_id)
    .fetch_one(&s.db)
    .await?;
    Ok(Json(row))
}

/// Takes a file off the page (the file itself stays, as other pages or issues may use it).
#[utoipa::path(delete, operation_id = "removeWikiPageAttachment", path = "/pages/{id}/attachments/{file_id}", tag = "wiki",
    params(("id" = Uuid, Path), ("file_id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn remove_attachment(
    State(s): State<AppState>,
    user: AuthUser,
    Path((page, file)): Path<(Uuid, Uuid)>,
) -> ApiResult<Json<OkOut>> {
    require_page_role(&s.db, user.id, page, Role::Member).await?;
    sqlx::query("DELETE FROM page_attachments WHERE page_id = $1 AND file_id = $2")
        .bind(page)
        .bind(file)
        .execute(&s.db)
        .await?;
    Ok(Json(OkOut { ok: true }))
}

// ---- labels --------------------------------------------------------------------------------

fn valid_label(l: &str) -> bool {
    let mut chars = l.chars();
    (1..=50).contains(&l.len())
        && chars
            .next()
            .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

#[derive(Serialize, Deserialize, ToSchema)]
pub struct Labels {
    pub labels: Vec<String>,
}

#[utoipa::path(get, operation_id = "getWikiPageLabels", path = "/pages/{id}/labels", tag = "wiki",
    params(("id" = Uuid, Path)), responses((status = 200, body = Labels), (status = 404)), security(("bearer" = [])))]
async fn get_labels(
    State(s): State<AppState>,
    user: AuthUser,
    Path(page): Path<Uuid>,
) -> ApiResult<Json<Labels>> {
    require_page_role(&s.db, user.id, page, Role::Viewer).await?;
    let labels: Vec<String> =
        sqlx::query_scalar("SELECT label FROM page_labels WHERE page_id = $1 ORDER BY label")
            .bind(page)
            .fetch_all(&s.db)
            .await?;
    Ok(Json(Labels { labels }))
}

/// Replaces the labels. They are stored in lower case; `Release Notes` becomes `release-notes`.
#[utoipa::path(put, operation_id = "putWikiPageLabels", path = "/pages/{id}/labels", tag = "wiki",
    params(("id" = Uuid, Path)), request_body = Labels,
    responses((status = 200, body = Labels), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn put_labels(
    State(s): State<AppState>,
    user: AuthUser,
    Path(page): Path<Uuid>,
    Json(b): Json<Labels>,
) -> ApiResult<Json<Labels>> {
    require_page_role(&s.db, user.id, page, Role::Member).await?;
    let mut labels: Vec<String> = b
        .labels
        .iter()
        .map(|l| {
            l.trim()
                .to_lowercase()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join("-")
        })
        .filter(|l| !l.is_empty())
        .collect();
    labels.sort();
    labels.dedup();
    if labels.len() > MAX_LABELS {
        return Err(ApiError::BadRequest("too many labels".into()));
    }
    if let Some(bad) = labels.iter().find(|l| !valid_label(l)) {
        return Err(ApiError::BadRequest(format!(
            "label \"{bad}\": lower-case letters, digits, - and _, at most 50"
        )));
    }
    let mut tx = s.db.begin().await?;
    sqlx::query("DELETE FROM page_labels WHERE page_id = $1")
        .bind(page)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO page_labels (page_id, label) SELECT $1, unnest($2::text[])")
        .bind(page)
        .bind(&labels)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(Labels { labels }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_are_short_lower_case_words() {
        for ok in ["release", "how-to", "q3_2026", "2fa"] {
            assert!(valid_label(ok), "{ok}");
        }
        for bad in ["", "-x", "Release", "a b", "ä", &"x".repeat(51)] {
            assert!(!valid_label(bad), "{bad}");
        }
    }

    #[test]
    fn comment_rooms_differ_from_editing_rooms() {
        let page = Uuid::new_v4();
        assert_ne!(
            comments_room(page),
            crate::services::collab::page_room(page)
        );
    }
}
