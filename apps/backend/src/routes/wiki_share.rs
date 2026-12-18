//! Public links to wiki pages, like "Share > Anyone with the link" of Confluence Cloud.
//!
//! Turning sharing on needs edit access to the page and creates a random token. Anybody holding the
//! link reads the published page (title and body, no draft, no comments, no sub pages) without an
//! account. Turning it off, moving the page to the trash or deleting it ends the link.

use axum::{
    extract::{Path, State},
    Json,
};
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use super::OkOut;
use crate::{
    error::{ApiError, ApiResult},
    security::auth::{random_token, AuthUser},
    security::authz::{require_page_role, Role},
    state::AppState,
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(get_share, enable_share, disable_share))
        .routes(routes!(read_shared))
}

#[derive(Serialize, ToSchema)]
pub struct ShareOut {
    /// The secret of the public link; absent while the page is not shared.
    pub token: Option<String>,
    pub shared_at: Option<DateTime<Utc>>,
}

async fn share_of(s: &AppState, id: Uuid) -> ApiResult<ShareOut> {
    let (token, shared_at): (Option<String>, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT share_token, shared_at FROM pages WHERE id = $1 AND deleted_at IS NULL",
    )
    .bind(id)
    .fetch_optional(&s.db)
    .await?
    .ok_or(ApiError::NotFound)?;
    Ok(ShareOut { token, shared_at })
}

/// Whether the page has a public link.
#[utoipa::path(get, operation_id = "getWikiPageShare", path = "/pages/{id}/share", tag = "wiki",
    params(("id" = Uuid, Path)), responses((status = 200, body = ShareOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn get_share(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ShareOut>> {
    require_page_role(&s.db, user.id, id, Role::Member).await?;
    Ok(Json(share_of(&s, id).await?))
}

/// Creates the public link. A page that is shared already keeps its link.
#[utoipa::path(put, operation_id = "enableWikiPageShare", path = "/pages/{id}/share", tag = "wiki",
    params(("id" = Uuid, Path)), responses((status = 200, body = ShareOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn enable_share(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ShareOut>> {
    require_page_role(&s.db, user.id, id, Role::Member).await?;
    sqlx::query(
        "UPDATE pages SET share_token = $2, shared_at = now()
          WHERE id = $1 AND deleted_at IS NULL AND share_token IS NULL",
    )
    .bind(id)
    .bind(random_token())
    .execute(&s.db)
    .await?;
    Ok(Json(share_of(&s, id).await?))
}

/// Ends the public link; the old address stops working for good.
#[utoipa::path(delete, operation_id = "disableWikiPageShare", path = "/pages/{id}/share", tag = "wiki",
    params(("id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn disable_share(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    require_page_role(&s.db, user.id, id, Role::Member).await?;
    sqlx::query("UPDATE pages SET share_token = NULL, shared_at = NULL WHERE id = $1")
        .bind(id)
        .execute(&s.db)
        .await?;
    Ok(Json(OkOut { ok: true }))
}

#[derive(Serialize, ToSchema)]
pub struct SharedPageOut {
    pub title: String,
    /// The published page, as the editor stores it.
    pub body: Value,
    pub updated_at: DateTime<Utc>,
}

/// A shared page, for anybody with the link. No login: the token is the access.
#[utoipa::path(get, operation_id = "readSharedWikiPage", path = "/shared/{token}", tag = "wiki",
    params(("token" = String, Path)), responses((status = 200, body = SharedPageOut), (status = 404)))]
async fn read_shared(
    State(s): State<AppState>,
    Path(token): Path<String>,
) -> ApiResult<Json<SharedPageOut>> {
    if token.len() > 100 {
        return Err(ApiError::NotFound);
    }
    let row: Option<(String, sqlx::types::Json<Value>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT title, body, updated_at FROM pages
          WHERE share_token = $1 AND deleted_at IS NULL",
    )
    .bind(&token)
    .fetch_optional(&s.db)
    .await?;
    let (title, body, updated_at) = row.ok_or(ApiError::NotFound)?;
    Ok(Json(SharedPageOut {
        title,
        body: body.0,
        updated_at,
    }))
}
