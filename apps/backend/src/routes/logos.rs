//! Own logos for boards, board groups and wiki spaces. A logo is a small image (PNG, JPEG, WebP or a
//! plain SVG, at most 256 KB) that is shown instead of the icon. Everybody who may see the thing
//! sees its logo; changing it needs the admin role on it.

use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Path, State},
    http::{header, HeaderValue},
    response::Response,
    Json,
};
use serde::Serialize;
use utoipa::ToSchema;
use utoipa_axum::{
    router::{OpenApiRouter, UtoipaMethodRouterExt},
    routes,
};
use uuid::Uuid;

use super::OkOut;
use crate::{
    error::{ApiError, ApiResult},
    routes::admin::favicon_type,
    security::{
        auth::AuthUser,
        authz::{
            require_list_role, require_space_role, require_wiki_space_role, require_workspace_role,
            Role,
        },
    },
    state::AppState,
};

const MAX_LOGO: usize = 256 * 1024;

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_logos))
        .routes(routes!(list_avatars))
        .routes(routes!(get_logo))
        .routes(routes!(put_logo).layer(DefaultBodyLimit::max(MAX_LOGO + 1024)))
        .routes(routes!(delete_logo))
}

fn kind_of(kind: &str) -> ApiResult<&'static str> {
    match kind {
        "list" => Ok("list"),
        "space" => Ok("space"),
        "wiki_space" => Ok("wiki_space"),
        "user" => Ok("user"),
        _ => Err(ApiError::NotFound),
    }
}

/// The caller needs `min` on the thing the logo belongs to (which also hides things they cannot see).
async fn require_owner(
    s: &AppState,
    user: &AuthUser,
    kind: &str,
    id: Uuid,
    min: Role,
) -> ApiResult<()> {
    match kind {
        "list" => {
            require_list_role(&s.db, user.id, id, min).await?;
        }
        "space" => {
            require_space_role(&s.db, user.id, id, min).await?;
        }
        // A profile picture is everybody's to see and its owner's to change.
        "user" => {
            if min >= Role::Admin && id != user.id {
                return Err(ApiError::Forbidden);
            }
        }
        _ => {
            require_wiki_space_role(&s.db, user.id, id, min).await?;
        }
    }
    Ok(())
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct LogoOut {
    pub kind: String,
    pub id: Uuid,
    /// Changes with every upload: part of the address so a new logo shows at once.
    pub version: i64,
}

/// Which boards, groups and wiki spaces of a project workspace have a logo.
#[utoipa::path(get, operation_id = "listLogos", path = "/workspaces/{id}/logos", tag = "logos",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<LogoOut>), (status = 404)),
    security(("bearer" = [])))]
async fn list_logos(
    State(s): State<AppState>,
    user: AuthUser,
    Path(wid): Path<Uuid>,
) -> ApiResult<Json<Vec<LogoOut>>> {
    require_workspace_role(&s.db, user.id, wid, Role::Viewer).await?;
    let rows = sqlx::query_as(
        "SELECT g.owner_kind AS kind, g.owner_id AS id, (extract(epoch FROM g.updated_at) * 1000)::bigint AS version
           FROM logos g
          WHERE (g.owner_kind = 'list' AND g.owner_id IN (SELECT id FROM lists WHERE workspace_id = $1))
             OR (g.owner_kind = 'space' AND g.owner_id IN (SELECT id FROM spaces WHERE workspace_id = $1))
             OR (g.owner_kind = 'wiki_space' AND g.owner_id IN (SELECT id FROM wiki_spaces WHERE workspace_id = $1))",
    )
    .bind(wid)
    .fetch_all(&s.db)
    .await?;
    Ok(Json(rows))
}

/// Who has a profile picture of their own, and its version.
#[utoipa::path(get, operation_id = "listAvatars", path = "/avatars", tag = "logos",
    responses((status = 200, body = Vec<LogoOut>)), security(("bearer" = [])))]
async fn list_avatars(State(s): State<AppState>, _user: AuthUser) -> ApiResult<Json<Vec<LogoOut>>> {
    let rows = sqlx::query_as(
        "SELECT owner_kind AS kind, owner_id AS id, (extract(epoch FROM updated_at) * 1000)::bigint AS version
           FROM logos WHERE owner_kind = 'user'",
    )
    .fetch_all(&s.db)
    .await?;
    Ok(Json(rows))
}

#[utoipa::path(get, operation_id = "getLogo", path = "/logos/{kind}/{id}", tag = "logos",
    params(("kind" = String, Path, description = "list, space, wiki_space or user"), ("id" = Uuid, Path)),
    responses((status = 200, description = "the image bytes"), (status = 404)), security(("bearer" = [])))]
async fn get_logo(
    State(s): State<AppState>,
    user: AuthUser,
    Path((kind, id)): Path<(String, Uuid)>,
) -> ApiResult<Response> {
    let kind = kind_of(&kind)?;
    require_owner(&s, &user, kind, id, Role::Viewer).await?;
    let row: Option<(Vec<u8>, String)> = sqlx::query_as(
        "SELECT bytes, content_type FROM logos WHERE owner_kind = $1 AND owner_id = $2",
    )
    .bind(kind)
    .bind(id)
    .fetch_optional(&s.db)
    .await?;
    let (bytes, ty) = row.ok_or(ApiError::NotFound)?;
    let mut resp = Response::new(axum::body::Body::from(bytes));
    let h = resp.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&ty).map_err(|e| ApiError::Internal(Box::new(e)))?,
    );
    // An uploaded SVG is only ever shown as an image; opened directly it is sandboxed.
    h.insert(
        "content-security-policy",
        HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'; sandbox"),
    );
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=300"),
    );
    Ok(resp)
}

#[utoipa::path(put, operation_id = "putLogo", path = "/logos/{kind}/{id}", tag = "logos",
    params(("kind" = String, Path), ("id" = Uuid, Path)),
    request_body(content = String, content_type = "application/octet-stream", description = "PNG, JPEG, WebP or a plain SVG, at most 256 KB"),
    responses((status = 200, body = LogoOut), (status = 400), (status = 403), (status = 404)),
    security(("bearer" = [])))]
async fn put_logo(
    State(s): State<AppState>,
    user: AuthUser,
    Path((kind, id)): Path<(String, Uuid)>,
    body: Bytes,
) -> ApiResult<Json<LogoOut>> {
    let kind = kind_of(&kind)?;
    require_owner(&s, &user, kind, id, Role::Admin).await?;
    if body.is_empty() || body.len() > MAX_LOGO {
        return Err(ApiError::BadRequest(
            "the logo must be between 1 byte and 256 KB".into(),
        ));
    }
    let ty = favicon_type(&body)
        .filter(|t| *t != "image/x-icon")
        .ok_or_else(|| ApiError::BadRequest("use a PNG, JPEG, WebP or a plain SVG".into()))?;
    let row = sqlx::query_as(
        "INSERT INTO logos (owner_kind, owner_id, content_type, bytes, updated_by)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (owner_kind, owner_id) DO UPDATE
            SET content_type = $3, bytes = $4, updated_at = now(), updated_by = $5
         RETURNING owner_kind AS kind, owner_id AS id, (extract(epoch FROM updated_at) * 1000)::bigint AS version",
    )
    .bind(kind)
    .bind(id)
    .bind(ty)
    .bind(body.to_vec())
    .bind(user.id)
    .fetch_one(&s.db)
    .await?;
    Ok(Json(row))
}

#[utoipa::path(delete, operation_id = "deleteLogo", path = "/logos/{kind}/{id}", tag = "logos",
    params(("kind" = String, Path), ("id" = Uuid, Path)),
    responses((status = 200, body = OkOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn delete_logo(
    State(s): State<AppState>,
    user: AuthUser,
    Path((kind, id)): Path<(String, Uuid)>,
) -> ApiResult<Json<OkOut>> {
    let kind = kind_of(&kind)?;
    require_owner(&s, &user, kind, id, Role::Admin).await?;
    sqlx::query("DELETE FROM logos WHERE owner_kind = $1 AND owner_id = $2")
        .bind(kind)
        .bind(id)
        .execute(&s.db)
        .await?;
    Ok(Json(OkOut { ok: true }))
}
