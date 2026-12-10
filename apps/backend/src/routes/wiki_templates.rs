//! Page templates of a wiki space: bodies to start a new page with, next to the built-in ones the
//! frontend brings. Everyone who can read the space sees them; whoever can write pages in it adds
//! one (usually by saving a page as a template); the author or an admin of the space removes it.

use axum::{
    extract::{DefaultBodyLimit, Path, State},
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;
use utoipa_axum::{
    router::{OpenApiRouter, UtoipaMethodRouterExt},
    routes,
};
use uuid::Uuid;

use super::OkOut;
use crate::{
    domain::rich::{self, Limits},
    error::{ApiError, ApiResult},
    security::auth::AuthUser,
    security::authz::{require_wiki_space_role, Role},
    state::AppState,
};

/// As much as a page may hold.
const BODY_LIMIT: usize = 4 * 1024 * 1024;
const MAX_TEMPLATES: i64 = 200;

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_templates, create_template).layer(DefaultBodyLimit::max(BODY_LIMIT)))
        .routes(routes!(delete_template))
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct PageTemplateOut {
    pub id: Uuid,
    pub space_id: Uuid,
    pub name: String,
    pub description: String,
    #[schema(value_type = Vec<Object>)]
    pub body: sqlx::types::Json<Value>,
    pub created_by: Option<Uuid>,
    pub created_by_name: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// The space's templates, by name.
#[utoipa::path(get, operation_id = "listWikiPageTemplates", path = "/wiki/spaces/{id}/templates", tag = "wiki",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<PageTemplateOut>), (status = 404)), security(("bearer" = [])))]
async fn list_templates(
    State(s): State<AppState>,
    user: AuthUser,
    Path(space): Path<Uuid>,
) -> ApiResult<Json<Vec<PageTemplateOut>>> {
    require_wiki_space_role(&s.db, user.id, space, Role::Viewer).await?;
    let rows = sqlx::query_as(
        "SELECT t.id, t.space_id, t.name, t.description, t.body, t.created_by,
                u.first_name || ' ' || u.last_name AS created_by_name, t.created_at FROM page_templates t LEFT JOIN users u ON u.id = t.created_by
          WHERE t.space_id = $1 ORDER BY lower(t.name), t.created_at LIMIT $2",
    )
    .bind(space)
    .bind(MAX_TEMPLATES)
    .fetch_all(&s.db)
    .await?;
    Ok(Json(rows))
}

#[derive(Deserialize, ToSchema)]
pub struct TemplateBody {
    /// Chosen by the client, so a retried request does not add it twice.
    pub id: Option<Uuid>,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[schema(value_type = Vec<Object>)]
    pub body: Value,
}

#[utoipa::path(post, operation_id = "createWikiPageTemplate", path = "/wiki/spaces/{id}/templates", tag = "wiki",
    params(("id" = Uuid, Path)), request_body = TemplateBody,
    responses((status = 200, body = PageTemplateOut), (status = 400), (status = 403), (status = 404), (status = 409)), security(("bearer" = [])))]
async fn create_template(
    State(s): State<AppState>,
    user: AuthUser,
    Path(space): Path<Uuid>,
    Json(b): Json<TemplateBody>,
) -> ApiResult<Json<PageTemplateOut>> {
    require_wiki_space_role(&s.db, user.id, space, Role::Member).await?;
    let name = b.name.trim();
    if name.is_empty() || name.chars().count() > 120 {
        return Err(ApiError::BadRequest(
            "name must have 1 to 120 characters".into(),
        ));
    }
    if b.description.chars().count() > 500 {
        return Err(ApiError::BadRequest("description is too long".into()));
    }
    rich::validate_doc_with(&b.body, Limits::PAGE)
        .map_err(|e| ApiError::BadRequest(format!("body: {e}")))?;
    let count: (i64,) = sqlx::query_as("SELECT count(*) FROM page_templates WHERE space_id = $1")
        .bind(space)
        .fetch_one(&s.db)
        .await?;
    if count.0 >= MAX_TEMPLATES {
        return Err(ApiError::BadRequest(
            "this space has too many templates".into(),
        ));
    }
    let id = b.id.unwrap_or_else(Uuid::new_v4);
    let inserted = sqlx::query(
        "INSERT INTO page_templates (id, space_id, name, description, body, created_by)
         VALUES ($1,$2,$3,$4,$5,$6) ON CONFLICT (id) DO NOTHING",
    )
    .bind(id)
    .bind(space)
    .bind(name)
    .bind(b.description.trim())
    .bind(&b.body)
    .bind(user.id)
    .execute(&s.db)
    .await?
    .rows_affected();
    let row = template(&s, id).await?;
    if inserted == 0 && (row.created_by != Some(user.id) || row.space_id != space) {
        return Err(ApiError::Conflict);
    }
    Ok(Json(row))
}

async fn template(s: &AppState, id: Uuid) -> ApiResult<PageTemplateOut> {
    sqlx::query_as(
        "SELECT t.id, t.space_id, t.name, t.description, t.body, t.created_by,
                u.first_name || ' ' || u.last_name AS created_by_name, t.created_at FROM page_templates t LEFT JOIN users u ON u.id = t.created_by WHERE t.id = $1",
    )
    .bind(id)
    .fetch_optional(&s.db)
    .await?
    .ok_or(ApiError::NotFound)
}

/// Removes a template: its author, or an admin of the space.
#[utoipa::path(delete, operation_id = "deleteWikiPageTemplate", path = "/page-templates/{id}", tag = "wiki",
    params(("id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn delete_template(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    let t = template(&s, id).await?;
    let scope = require_wiki_space_role(&s.db, user.id, t.space_id, Role::Viewer).await?;
    if t.created_by != Some(user.id) && scope.role < Role::Admin {
        return Err(ApiError::Forbidden);
    }
    if scope.role < Role::Member {
        return Err(ApiError::Forbidden);
    }
    sqlx::query("DELETE FROM page_templates WHERE id = $1")
        .bind(id)
        .execute(&s.db)
        .await?;
    Ok(Json(OkOut { ok: true }))
}
