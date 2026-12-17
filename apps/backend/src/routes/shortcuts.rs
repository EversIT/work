//! Shortcuts of a project: named web links shown in its side navigation. Only `http` and `https`
//! addresses are kept, so a link can never run script or open a local file.

use axum::{
    extract::{Path, State},
    Json,
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use super::OkOut;
use crate::{
    error::{ApiError, ApiResult},
    security::auth::AuthUser,
    security::authz::{require_workspace_role, require_workspace_scoped, Role},
    state::AppState,
    util::short,
};

const MAX_SHORTCUTS: i64 = 20;

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_shortcuts, create_shortcut))
        .routes(routes!(update_shortcut, delete_shortcut))
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct ShortcutOut {
    pub id: Uuid,
    pub name: String,
    pub url: String,
}

/// The address in its normal form, if it is a web address with a host.
fn clean_url(raw: &str) -> ApiResult<String> {
    let raw = raw.trim();
    if raw.chars().count() > 2000 || raw.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(ApiError::BadRequest("the address is not valid".into()));
    }
    let u = url::Url::parse(raw)
        .map_err(|_| ApiError::BadRequest("the address is not a valid URL".into()))?;
    if !matches!(u.scheme(), "http" | "https") || u.host_str().is_none() {
        return Err(ApiError::BadRequest(
            "only http and https addresses can be linked".into(),
        ));
    }
    if !u.username().is_empty() || u.password().is_some() {
        return Err(ApiError::BadRequest(
            "the address must not contain a login".into(),
        ));
    }
    Ok(u.to_string())
}

#[utoipa::path(get, operation_id = "listShortcuts", path = "/workspaces/{id}/shortcuts", tag = "shortcuts",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<ShortcutOut>), (status = 404)), security(("bearer" = [])))]
async fn list_shortcuts(
    State(s): State<AppState>,
    user: AuthUser,
    Path(wid): Path<Uuid>,
) -> ApiResult<Json<Vec<ShortcutOut>>> {
    require_workspace_role(&s.db, user.id, wid, Role::Viewer).await?;
    Ok(Json(
        sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT id, name, url FROM shortcuts WHERE workspace_id = $1 ORDER BY created_at LIMIT {MAX_SHORTCUTS}"
        )))
        .bind(wid)
        .fetch_all(&s.db)
        .await?,
    ))
}

#[derive(Deserialize, ToSchema)]
pub struct ShortcutBody {
    pub name: Option<String>,
    pub url: Option<String>,
}

#[utoipa::path(post, operation_id = "createShortcut", path = "/workspaces/{id}/shortcuts", tag = "shortcuts",
    params(("id" = Uuid, Path)), request_body = ShortcutBody,
    responses((status = 200, body = ShortcutOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn create_shortcut(
    State(s): State<AppState>,
    user: AuthUser,
    Path(wid): Path<Uuid>,
    Json(b): Json<ShortcutBody>,
) -> ApiResult<Json<ShortcutOut>> {
    require_workspace_role(&s.db, user.id, wid, Role::Member).await?;
    let name = b.name.as_deref().map(str::trim).unwrap_or_default();
    short(name, 60, "name")?;
    let url = clean_url(b.url.as_deref().unwrap_or_default())?;
    let (n,): (i64,) = sqlx::query_as("SELECT count(*) FROM shortcuts WHERE workspace_id = $1")
        .bind(wid)
        .fetch_one(&s.db)
        .await?;
    if n >= MAX_SHORTCUTS {
        return Err(ApiError::BadRequest("too many shortcuts".into()));
    }
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO shortcuts (id, workspace_id, name, url, created_by) VALUES ($1,$2,$3,$4,$5)",
    )
    .bind(id)
    .bind(wid)
    .bind(name)
    .bind(&url)
    .bind(user.id)
    .execute(&s.db)
    .await?;
    Ok(Json(ShortcutOut {
        id,
        name: name.to_owned(),
        url,
    }))
}

#[utoipa::path(patch, operation_id = "updateShortcut", path = "/shortcuts/{id}", tag = "shortcuts",
    params(("id" = Uuid, Path)), request_body = ShortcutBody,
    responses((status = 200, body = ShortcutOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn update_shortcut(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<ShortcutBody>,
) -> ApiResult<Json<ShortcutOut>> {
    require_workspace_scoped(&s.db, user.id, "shortcuts", id, Role::Member).await?;
    let name = b.name.as_deref().map(str::trim);
    if let Some(n) = name {
        short(n, 60, "name")?;
    }
    let url = b.url.as_deref().map(clean_url).transpose()?;
    Ok(Json(
        sqlx::query_as(
            "UPDATE shortcuts SET name = COALESCE($2, name), url = COALESCE($3, url) WHERE id = $1
             RETURNING id, name, url",
        )
        .bind(id)
        .bind(name)
        .bind(url)
        .fetch_one(&s.db)
        .await?,
    ))
}

#[utoipa::path(delete, operation_id = "deleteShortcut", path = "/shortcuts/{id}", tag = "shortcuts",
    params(("id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn delete_shortcut(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    require_workspace_scoped(&s.db, user.id, "shortcuts", id, Role::Member).await?;
    sqlx::query("DELETE FROM shortcuts WHERE id = $1")
        .bind(id)
        .execute(&s.db)
        .await?;
    Ok(Json(OkOut { ok: true }))
}

#[cfg(test)]
mod tests {
    use super::clean_url;

    #[test]
    fn only_plain_web_addresses_are_kept() {
        assert_eq!(
            clean_url(" https://ci.example.com/job?a=1 ").unwrap(),
            "https://ci.example.com/job?a=1"
        );
        assert!(clean_url("http://localhost:3000").is_ok());
        for bad in [
            "javascript:alert(1)",
            "data:text/html,x",
            "file:///etc/passwd",
            "ftp://example.com",
            "https://user:pw@example.com",
            "https://exa mple.com",
            "example.com",
            "",
            "https://",
        ] {
            assert!(clean_url(bad).is_err(), "{bad}");
        }
    }
}
