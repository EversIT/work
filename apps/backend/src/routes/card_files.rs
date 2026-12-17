//! Files attached to an issue: what is dropped into its description lands here, and files can be
//! added to or taken off the issue's attachments.

use axum::{
    extract::{Path, State},
    Json,
};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use super::wiki_extras::{AttachBody, AttachmentOut};
use super::OkOut;
use crate::{
    error::{ApiError, ApiResult},
    security::auth::AuthUser,
    security::authz::{require_card_role, Role},
    services::events::{emit, Event},
    state::AppState,
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_attachments, add_attachment))
        .routes(routes!(remove_attachment))
}

const ROW: &str = "SELECT f.id, f.name, f.content_type, f.size, a.added_by, a.added_at
                     FROM card_attachments a JOIN files f ON f.id = a.file_id";

#[utoipa::path(get, operation_id = "listCardAttachments", path = "/cards/{id}/attachments", tag = "cards",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<AttachmentOut>), (status = 404)), security(("bearer" = [])))]
pub(super) async fn list_attachments(
    State(s): State<AppState>,
    user: AuthUser,
    Path(card): Path<Uuid>,
) -> ApiResult<Json<Vec<AttachmentOut>>> {
    require_card_role(&s.db, user.id, card, Role::Viewer).await?;
    let rows = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{ROW} WHERE a.card_id = $1 ORDER BY a.added_at, f.name"
    )))
    .bind(card)
    .fetch_all(&s.db)
    .await?;
    Ok(Json(rows))
}

#[utoipa::path(post, operation_id = "addCardAttachment", path = "/cards/{id}/attachments", tag = "cards",
    params(("id" = Uuid, Path)), request_body = AttachBody,
    responses((status = 200, body = AttachmentOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn add_attachment(
    State(s): State<AppState>,
    user: AuthUser,
    Path(card): Path<Uuid>,
    Json(b): Json<AttachBody>,
) -> ApiResult<Json<AttachmentOut>> {
    let scope = require_card_role(&s.db, user.id, card, Role::Member).await?;
    let file: Option<(Uuid, Option<Uuid>)> =
        sqlx::query_as("SELECT project_id, created_by FROM files WHERE id = $1")
            .bind(b.file_id)
            .fetch_optional(&s.db)
            .await?;
    let not_ours = || ApiError::BadRequest("file_id is not a file of this project".into());
    let (project, uploader) = file.ok_or_else(not_ours)?;
    if project != scope.project_id {
        return Err(not_ours());
    }
    // Only one's own uploads: someone else's file is not attached (and made readable) around them.
    if uploader != Some(user.id) {
        return Err(ApiError::Forbidden);
    }
    let added = sqlx::query(
        "INSERT INTO card_attachments (card_id, file_id, added_by) VALUES ($1,$2,$3) ON CONFLICT DO NOTHING",
    )
    .bind(card)
    .bind(b.file_id)
    .bind(user.id)
    .execute(&s.db)
    .await?;
    let row: AttachmentOut = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{ROW} WHERE a.card_id = $1 AND a.file_id = $2"
    )))
    .bind(card)
    .bind(b.file_id)
    .fetch_one(&s.db)
    .await?;
    // Attaching the same file again changes nothing, so it is not news either.
    if added.rows_affected() > 0 {
        // The name only: a file id in an issue's activity would let its readers open the file.
        let mut db = s.db.acquire().await?;
        crate::services::history::show(
            &mut db,
            card,
            "attachment",
            None,
            Some(&row.name),
            Some(user.id),
        )
        .await?;
        crate::routes::activities::publish_changed(&s, card);
        emit(
            &s,
            Event::CardChanged {
                card_id: card,
                workspace_id: scope.workspace_id,
                kind: "attachment_added",
                detail: serde_json::json!({"file": {"id": b.file_id, "name": row.name}}),
                actor: Some(user.id),
            },
        );
    }
    Ok(Json(row))
}

/// Takes a file off the issue (the file itself stays, as other issues or pages may use it).
#[utoipa::path(delete, operation_id = "removeCardAttachment", path = "/cards/{id}/attachments/{file_id}", tag = "cards",
    params(("id" = Uuid, Path), ("file_id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn remove_attachment(
    State(s): State<AppState>,
    user: AuthUser,
    Path((card, file)): Path<(Uuid, Uuid)>,
) -> ApiResult<Json<OkOut>> {
    let scope = require_card_role(&s.db, user.id, card, Role::Member).await?;
    let gone: Option<(String,)> = sqlx::query_as(
        "DELETE FROM card_attachments a USING files f
          WHERE a.card_id = $1 AND a.file_id = $2 AND f.id = a.file_id RETURNING f.name",
    )
    .bind(card)
    .bind(file)
    .fetch_optional(&s.db)
    .await?;
    if let Some((name,)) = gone {
        let mut db = s.db.acquire().await?;
        crate::services::history::show(
            &mut db,
            card,
            "attachment",
            Some(&name),
            None,
            Some(user.id),
        )
        .await?;
        crate::routes::activities::publish_changed(&s, card);
        emit(
            &s,
            Event::CardChanged {
                card_id: card,
                workspace_id: scope.workspace_id,
                kind: "attachment_removed",
                detail: serde_json::json!({"file": {"id": file, "name": name}}),
                actor: Some(user.id),
            },
        );
    }
    Ok(Json(OkOut { ok: true }))
}
