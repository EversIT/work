//! Docs of a project: links from a project to wiki spaces or single pages, listed with the
//! project. A link grants nothing: the list only shows what the reader may open in the wiki.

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
    security::authz::{
        require_page_role, require_wiki_space_role, require_workspace_role,
        require_workspace_scoped, Role,
    },
    state::AppState,
};

const MAX_DOCS: i64 = 30;

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_docs, add_doc))
        .routes(routes!(remove_doc))
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct DocOut {
    pub id: Uuid,
    pub space_id: Uuid,
    pub space_key: String,
    pub space_name: String,
    /// The linked page; `null` links the whole space.
    pub page_id: Option<Uuid>,
    /// The page's number in its space (the space's home page for a space link).
    pub page_number: Option<i32>,
    pub page_title: Option<String>,
}

const SELECT: &str =
    "SELECT d.id, d.space_id, ws.key AS space_key, ws.name AS space_name, d.page_id,
        COALESCE(pg.number, hp.number) AS page_number, pg.title AS page_title
   FROM project_docs d
   JOIN wiki_spaces ws ON ws.id = d.space_id AND ws.deleted_at IS NULL
   LEFT JOIN pages pg ON pg.id = d.page_id AND pg.deleted_at IS NULL
   LEFT JOIN pages hp ON hp.id = ws.homepage_id";

/// Whether the caller may open what a link points at.
async fn readable(s: &AppState, user: &AuthUser, d: &DocOut) -> bool {
    match d.page_id {
        Some(p) => require_page_role(&s.db, user.id, p, Role::Viewer)
            .await
            .is_ok(),
        None => require_wiki_space_role(&s.db, user.id, d.space_id, Role::Viewer)
            .await
            .is_ok(),
    }
}

#[utoipa::path(get, operation_id = "listDocs", path = "/workspaces/{id}/docs", tag = "docs",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<DocOut>), (status = 404)), security(("bearer" = [])))]
async fn list_docs(
    State(s): State<AppState>,
    user: AuthUser,
    Path(wid): Path<Uuid>,
) -> ApiResult<Json<Vec<DocOut>>> {
    require_workspace_role(&s.db, user.id, wid, Role::Viewer).await?;
    let rows: Vec<DocOut> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SELECT} WHERE d.workspace_id = $1 AND (d.page_id IS NULL OR pg.id IS NOT NULL)
          ORDER BY d.created_at LIMIT {MAX_DOCS}"
    )))
    .bind(wid)
    .fetch_all(&s.db)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for d in rows {
        if readable(&s, &user, &d).await {
            out.push(d);
        }
    }
    Ok(Json(out))
}

#[derive(Deserialize, ToSchema)]
pub struct DocBody {
    pub space_id: Uuid,
    /// A page of that space; leave out to link the whole space.
    pub page_id: Option<Uuid>,
}

#[utoipa::path(post, operation_id = "addDoc", path = "/workspaces/{id}/docs", tag = "docs",
    params(("id" = Uuid, Path)), request_body = DocBody,
    responses((status = 200, body = DocOut), (status = 400), (status = 403), (status = 404), (status = 409)), security(("bearer" = [])))]
async fn add_doc(
    State(s): State<AppState>,
    user: AuthUser,
    Path(wid): Path<Uuid>,
    Json(b): Json<DocBody>,
) -> ApiResult<Json<DocOut>> {
    require_workspace_role(&s.db, user.id, wid, Role::Member).await?;
    // The space must be one of this project's, and the caller must be able to read it (and the page).
    let ok: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM wiki_spaces WHERE id = $1 AND workspace_id = $2 AND deleted_at IS NULL)",
    )
    .bind(b.space_id)
    .bind(wid)
    .fetch_one(&s.db)
    .await?;
    if !ok {
        return Err(ApiError::BadRequest("unknown wiki space".into()));
    }
    require_wiki_space_role(&s.db, user.id, b.space_id, Role::Viewer).await?;
    if let Some(p) = b.page_id {
        let in_space: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pages WHERE id = $1 AND space_id = $2 AND deleted_at IS NULL)",
        )
        .bind(p)
        .bind(b.space_id)
        .fetch_one(&s.db)
        .await?;
        if !in_space {
            return Err(ApiError::BadRequest("unknown page".into()));
        }
        require_page_role(&s.db, user.id, p, Role::Viewer).await?;
    }
    let (n,): (i64,) = sqlx::query_as("SELECT count(*) FROM project_docs WHERE workspace_id = $1")
        .bind(wid)
        .fetch_one(&s.db)
        .await?;
    if n >= MAX_DOCS {
        return Err(ApiError::BadRequest("too many docs".into()));
    }
    let id = Uuid::new_v4();
    // The unique index turns a second link to the same thing into a conflict.
    sqlx::query(
        "INSERT INTO project_docs (id, workspace_id, space_id, page_id, added_by) VALUES ($1,$2,$3,$4,$5)",
    )
    .bind(id)
    .bind(wid)
    .bind(b.space_id)
    .bind(b.page_id)
    .bind(user.id)
    .execute(&s.db)
    .await?;
    let d: DocOut = sqlx::query_as(sqlx::AssertSqlSafe(format!("{SELECT} WHERE d.id = $1")))
        .bind(id)
        .fetch_one(&s.db)
        .await?;
    Ok(Json(d))
}

#[utoipa::path(delete, operation_id = "removeDoc", path = "/docs/{id}", tag = "docs",
    params(("id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn remove_doc(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    require_workspace_scoped(&s.db, user.id, "project_docs", id, Role::Member).await?;
    sqlx::query("DELETE FROM project_docs WHERE id = $1")
        .bind(id)
        .execute(&s.db)
        .await?;
    Ok(Json(OkOut { ok: true }))
}
