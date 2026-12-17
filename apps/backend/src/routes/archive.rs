//! The archive of a board: issues put away without deleting them.
//!
//! Archiving hides an issue (and its sub-issues) everywhere, exactly as a deletion does, but keeps
//! when it happened and who did it, so the archive can list it and bring it back. It does not
//! count as a deletion: no automation or webhook for deleted issues fires.

use axum::{
    extract::{Path, State},
    Json,
};
use chrono::{DateTime, Utc};
use serde::Serialize;
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use super::OkOut;
use crate::{
    error::ApiResult,
    security::{
        auth::AuthUser,
        authz::{
            require_card_role, require_card_role_archived, require_list_role, require_role,
            visible_cards_sql, Role,
        },
    },
    state::AppState,
};

const MAX_ARCHIVED: i64 = 500;

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(archive_card))
        .routes(routes!(restore_card))
        .routes(routes!(list_archived))
}

/// Puts the issue and its sub-issues into the archive.
#[utoipa::path(post, operation_id = "archiveCard", path = "/cards/{id}/archive", tag = "cards",
    params(("id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 403), (status = 404)),
    security(("bearer" = [])))]
async fn archive_card(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    require_card_role(&s.db, user.id, id, Role::Member).await?;
    sqlx::query(
        "WITH RECURSIVE d AS (SELECT id FROM cards WHERE id = $1 UNION SELECT c.id FROM cards c JOIN d ON c.parent_id = d.id)
         UPDATE cards SET deleted_at = now(), archived_at = now(), archived_by = $2
          WHERE id IN (SELECT id FROM d) AND deleted_at IS NULL",
    )
    .bind(id)
    .bind(user.id)
    .execute(&s.db)
    .await?;
    super::activities::publish_changed(&s, id);
    Ok(Json(OkOut { ok: true }))
}

/// Brings an archived issue back, with the sub-issues that were archived with it. An issue whose
/// parent is still hidden comes back without a parent.
#[utoipa::path(post, operation_id = "restoreCard", path = "/cards/{id}/restore", tag = "cards",
    params(("id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 403), (status = 404)),
    security(("bearer" = [])))]
async fn restore_card(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    require_card_role_archived(&s.db, user.id, id, Role::Member).await?;
    let mut tx = s.db.begin().await?;
    let done = sqlx::query(
        "WITH RECURSIVE d AS (SELECT id FROM cards WHERE id = $1 AND archived_at IS NOT NULL
                              UNION SELECT c.id FROM cards c JOIN d ON c.parent_id = d.id WHERE c.archived_at IS NOT NULL)
         UPDATE cards SET deleted_at = NULL, archived_at = NULL, archived_by = NULL
          WHERE id IN (SELECT id FROM d)",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    if done.rows_affected() == 0 {
        return Err(crate::error::ApiError::NotFound);
    }
    sqlx::query(
        "UPDATE cards SET parent_id = NULL
          WHERE id = $1 AND parent_id IN (SELECT id FROM cards WHERE deleted_at IS NOT NULL)",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    super::activities::publish_changed(&s, id);
    Ok(Json(OkOut { ok: true }))
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct ArchivedIssue {
    pub card_id: Uuid,
    pub key: String,
    pub title: String,
    /// The column it was in when it was archived.
    pub stage: String,
    pub archived_at: DateTime<Utc>,
    pub archived_by: Option<String>,
}

/// The archived issues of a board the caller may see, newest first.
#[utoipa::path(get, operation_id = "listArchivedIssues", path = "/lists/{id}/archived", tag = "lists",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<ArchivedIssue>), (status = 404)),
    security(("bearer" = [])))]
async fn list_archived(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<ArchivedIssue>>> {
    let scope = require_list_role(&s.db, user.id, id, Role::Viewer).await?;
    let admin = require_role(&s.db, user.id, scope.project_id, Role::Viewer).await? >= Role::Admin;
    let vis = visible_cards_sql("c", 3, 2);
    let sql = format!(
        "SELECT c.id AS card_id,
                (SELECT w.key_prefix || '-' || c.number FROM workspaces w WHERE w.id = c.workspace_id) AS key,
                COALESCE((SELECT c.data ->> tf.slug FROM fields tf WHERE (tf.card_type_id = c.card_type_id OR tf.card_type_id IS NULL) AND tf.is_title AND tf.deleted_at IS NULL LIMIT 1), '') AS title,
                st.name AS stage, c.archived_at,
                (SELECT u.first_name || ' ' || u.last_name FROM users u WHERE u.id = c.archived_by) AS archived_by
           FROM cards c JOIN card_lists cl ON cl.card_id = c.id AND cl.list_id = $1
           JOIN list_stages st ON st.id = cl.list_stage_id
          WHERE c.archived_at IS NOT NULL AND {vis}
          ORDER BY c.archived_at DESC, c.number DESC LIMIT {MAX_ARCHIVED}"
    );
    let rows = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(user.id)
        .bind(admin)
        .fetch_all(&s.db)
        .await?;
    Ok(Json(rows))
}
