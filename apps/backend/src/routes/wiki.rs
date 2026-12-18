//! The wiki: spaces of pages inside a workspace (what the app calls a project).
//!
//! * Access to a space follows the rules of spaces of lists (`require_wiki_space_role`); pages can
//!   be restricted further (`require_page_role`): a view restriction hides a page and everything
//!   below it, an edit restriction protects that page. Space admins always keep access.
//! * Pages are edited live through the same Yjs protocol as issue fields (`services::collab`). The
//!   editor saves the document's JSON here with `keep_collab`, any other write ends the session.
//! * Every saved change is a version. Saves of one author in quick succession (the editor saves a
//!   moment after each pause) are one version; a message or a new author starts
//!   the next one.
//! * The tree is read one level at a time, so a space with tens of thousands of pages (an import)
//!   never has to be sent at once.

use axum::{
    extract::{DefaultBodyLimit, Path, Query, State},
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::{
    router::{OpenApiRouter, UtoipaMethodRouterExt},
    routes,
};
use uuid::Uuid;

use super::spaces::{check_grant_role, GrantBody, GrantOut};
use super::OkOut;
use crate::{
    domain::rich::{self, Limits},
    error::{ApiError, ApiResult},
    security::auth::{still_valid, AuthUser},
    security::authz::{
        is_project_member, require_membership, require_page_role, require_wiki_space_role,
        require_workspace_role, Role, WikiScope,
    },
    services::collab::{self, DocKey, PresenceBody, SyncBody, SyncOut},
    state::AppState,
    util::short,
};

/// Requests that carry a whole page: the global 1 MiB limit is too small for long pages.
const PAGE_BODY_LIMIT: usize = 8 * 1024 * 1024;
/// Saves of the same author within this time are one version.
const SQUASH_MINUTES: i32 = 10;
const MAX_CHILDREN: i64 = 1_000;
const MAX_VERSIONS: i64 = 500;

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_spaces, create_space))
        .routes(routes!(get_space, update_space, delete_space))
        .routes(routes!(list_grants))
        .routes(routes!(put_grant, delete_grant))
        .routes(routes!(list_pages, create_page).layer(DefaultBodyLimit::max(PAGE_BODY_LIMIT)))
        .routes(routes!(trash))
        .routes(routes!(get_page_by_number))
        .routes(
            routes!(get_page, update_page, delete_page)
                .layer(DefaultBodyLimit::max(PAGE_BODY_LIMIT)),
        )
        .routes(routes!(move_page))
        .routes(routes!(put_draft, discard_draft))
        .routes(routes!(publish_page))
        .routes(routes!(export_markdown))
        .routes(routes!(restore_page))
        .routes(routes!(list_versions))
        .routes(routes!(get_version))
        .routes(routes!(restore_version))
        .routes(routes!(get_restrictions, put_restrictions))
        .routes(routes!(search))
        .routes(routes!(page_sync).layer(DefaultBodyLimit::max(PAGE_BODY_LIMIT)))
        .routes(routes!(page_events))
        .routes(routes!(page_presence))
}

fn empty_doc() -> Value {
    serde_json::json!([{"type": "p", "children": [{"text": ""}]}])
}

fn check_access_type(v: &str) -> ApiResult<()> {
    if v == "public" || v == "private" {
        Ok(())
    } else {
        Err(ApiError::BadRequest(
            "access_type must be public or private".into(),
        ))
    }
}

/// `ENG`, `HR2`: 2-10 capitals and digits, starting with a letter.
fn check_key(key: &str) -> ApiResult<()> {
    let ok = (2..=10).contains(&key.len())
        && key.starts_with(|c: char| c.is_ascii_uppercase())
        && key
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
    if ok {
        Ok(())
    } else {
        Err(ApiError::BadRequest(
            "key must be 2-10 capital letters or digits, starting with a letter".into(),
        ))
    }
}

/// A validated page body and its text for the search index.
fn page_body(v: &Value) -> ApiResult<String> {
    rich::validate_doc_with(v, Limits::PAGE)
        .map_err(|e| ApiError::BadRequest(format!("body: {e}")))?;
    Ok(rich::to_markdown(v))
}

// ---- spaces --------------------------------------------------------------------------------

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct WikiSpaceOut {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub key: String,
    pub name: String,
    pub description: String,
    pub access_type: String,
    pub homepage_id: Option<Uuid>,
    /// The home page's number in the space, for its address.
    pub homepage_number: Option<i32>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// May the caller change the space's settings and permissions?
    #[sqlx(default)]
    pub can_admin: bool,
}

const SPACE_COLS: &str =
    "id, workspace_id, key, name, description, access_type, homepage_id,
     (SELECT hp.number FROM pages hp WHERE hp.id = homepage_id) AS homepage_number, created_at, updated_at";

/// Wiki spaces of the workspace that the caller can see.
#[utoipa::path(get, operation_id = "listWikiSpaces", path = "/workspaces/{id}/wiki/spaces", tag = "wiki",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<WikiSpaceOut>), (status = 404)), security(("bearer" = [])))]
async fn list_spaces(
    State(s): State<AppState>,
    user: AuthUser,
    Path(wid): Path<Uuid>,
) -> ApiResult<Json<Vec<WikiSpaceOut>>> {
    list_spaces_for(&s, user.id, wid).await.map(Json)
}

pub(crate) async fn list_spaces_for(
    s: &AppState,
    user_id: Uuid,
    wid: Uuid,
) -> ApiResult<Vec<WikiSpaceOut>> {
    let project = require_workspace_role(&s.db, user_id, wid, Role::Viewer).await?;
    let (role, restricted) = require_membership(&s.db, user_id, project, Role::Viewer).await?;
    let rows = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {SPACE_COLS},
                ($2 OR ((ws.access_type <> 'public' OR $3) AND EXISTS (
                    SELECT 1 FROM resource_grants g WHERE g.resource_type = 'wiki_space'
                       AND g.resource_id = ws.id AND g.user_id = $4
                       AND g.role IN ('admin','owner')))) AS can_admin
           FROM wiki_spaces ws
          WHERE ws.workspace_id = $1 AND ws.deleted_at IS NULL
            AND ($2 OR (ws.access_type = 'public' AND NOT $3)
                 OR EXISTS (SELECT 1 FROM resource_grants g WHERE g.resource_type = 'wiki_space'
                             AND g.resource_id = ws.id AND g.user_id = $4))
          ORDER BY lower(ws.name)"
    )))
    .bind(wid)
    .bind(role >= Role::Admin)
    .bind(restricted)
    .bind(user_id)
    .fetch_all(&s.db)
    .await?;
    Ok(rows)
}

#[derive(Deserialize, ToSchema)]
pub struct WikiSpaceBody {
    /// 2-10 capitals or digits, unique in the workspace (`ENG`).
    pub key: String,
    pub name: String,
    pub description: Option<String>,
    /// `public` (default) or `private`.
    pub access_type: Option<String>,
}

/// Creates a space with its home page.
#[utoipa::path(post, operation_id = "createWikiSpace", path = "/workspaces/{id}/wiki/spaces", tag = "wiki",
    params(("id" = Uuid, Path)), request_body = WikiSpaceBody,
    responses((status = 200, body = WikiSpaceOut), (status = 400), (status = 403), (status = 404), (status = 409)), security(("bearer" = [])))]
async fn create_space(
    State(s): State<AppState>,
    user: AuthUser,
    Path(wid): Path<Uuid>,
    Json(b): Json<WikiSpaceBody>,
) -> ApiResult<Json<WikiSpaceOut>> {
    require_workspace_role(&s.db, user.id, wid, Role::Member).await?;
    let key = b.key.trim().to_uppercase();
    check_key(&key)?;
    short(&b.name, 100, "name")?;
    let description = b.description.as_deref().unwrap_or("").trim();
    if description.chars().count() > 2000 {
        return Err(ApiError::BadRequest("description is too long".into()));
    }
    let access = b.access_type.as_deref().unwrap_or("public");
    check_access_type(access)?;
    let (id, home) = (Uuid::new_v4(), Uuid::new_v4());
    let mut tx = s.db.begin().await?;
    sqlx::query(
        "INSERT INTO wiki_spaces (id, workspace_id, key, name, description, access_type, created_by)
         VALUES ($1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(id)
    .bind(wid)
    .bind(&key)
    .bind(b.name.trim())
    .bind(description)
    .bind(access)
    .bind(user.id)
    .execute(&mut *tx)
    .await?; // a key in use is a unique violation: 409
    insert_page(
        &mut tx,
        home,
        id,
        None,
        b.name.trim(),
        &empty_doc(),
        "",
        "page",
        0.0,
        user.id,
    )
    .await?;
    sqlx::query("UPDATE wiki_spaces SET homepage_id = $2 WHERE id = $1")
        .bind(id)
        .bind(home)
        .execute(&mut *tx)
        .await?;
    if access == "private" {
        // The creator must not lock themselves out of their own private space.
        sqlx::query("INSERT INTO resource_grants (resource_type, resource_id, user_id, role) VALUES ('wiki_space',$1,$2,'admin')")
            .bind(id).bind(user.id).execute(&mut *tx).await?;
    }
    let mut row: WikiSpaceOut = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {SPACE_COLS} FROM wiki_spaces WHERE id = $1"
    )))
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    row.can_admin = require_wiki_space_role(&s.db, user.id, id, Role::Admin)
        .await
        .is_ok();
    Ok(Json(row))
}

#[utoipa::path(get, operation_id = "getWikiSpace", path = "/wiki/spaces/{id}", tag = "wiki",
    params(("id" = Uuid, Path)), responses((status = 200, body = WikiSpaceOut), (status = 404)), security(("bearer" = [])))]
async fn get_space(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<WikiSpaceOut>> {
    let scope = require_wiki_space_role(&s.db, user.id, id, Role::Viewer).await?;
    let mut row: WikiSpaceOut = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {SPACE_COLS} FROM wiki_spaces WHERE id = $1"
    )))
    .bind(id)
    .fetch_one(&s.db)
    .await?;
    row.can_admin = scope.role >= Role::Admin;
    Ok(Json(row))
}

#[derive(Deserialize, ToSchema)]
pub struct WikiSpacePatch {
    pub name: Option<String>,
    pub description: Option<String>,
    /// Admins only.
    pub access_type: Option<String>,
    /// A page of this space.
    pub homepage_id: Option<Uuid>,
}

#[utoipa::path(patch, operation_id = "updateWikiSpace", path = "/wiki/spaces/{id}", tag = "wiki",
    params(("id" = Uuid, Path)), request_body = WikiSpacePatch,
    responses((status = 200, body = WikiSpaceOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn update_space(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<WikiSpacePatch>,
) -> ApiResult<Json<WikiSpaceOut>> {
    let min = if b.access_type.is_some() {
        Role::Admin
    } else {
        Role::Member
    };
    let scope = require_wiki_space_role(&s.db, user.id, id, min).await?;
    if let Some(n) = &b.name {
        short(n, 100, "name")?;
    }
    if b.description
        .as_ref()
        .is_some_and(|d| d.chars().count() > 2000)
    {
        return Err(ApiError::BadRequest("description is too long".into()));
    }
    if let Some(a) = &b.access_type {
        check_access_type(a)?;
    }
    if let Some(home) = b.homepage_id {
        let ok: Option<(Uuid,)> = sqlx::query_as(
            "SELECT id FROM pages WHERE id = $1 AND space_id = $2 AND deleted_at IS NULL",
        )
        .bind(home)
        .bind(id)
        .fetch_optional(&s.db)
        .await?;
        ok.ok_or_else(|| ApiError::BadRequest("homepage_id is not a page of this space".into()))?;
    }
    let mut row: WikiSpaceOut = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE wiki_spaces SET name = COALESCE($2, name), description = COALESCE($3, description),
                access_type = COALESCE($4, access_type), homepage_id = COALESCE($5, homepage_id),
                updated_at = now()
          WHERE id = $1 RETURNING {SPACE_COLS}"
    )))
    .bind(id)
    .bind(b.name.as_deref().map(str::trim))
    .bind(b.description.as_deref().map(str::trim))
    .bind(&b.access_type)
    .bind(b.homepage_id)
    .fetch_one(&s.db)
    .await?;
    row.can_admin = scope.role >= Role::Admin;
    Ok(Json(row))
}

#[utoipa::path(delete, operation_id = "deleteWikiSpace", path = "/wiki/spaces/{id}", tag = "wiki",
    params(("id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn delete_space(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    require_wiki_space_role(&s.db, user.id, id, Role::Admin).await?;
    sqlx::query("UPDATE wiki_spaces SET deleted_at = now() WHERE id = $1")
        .bind(id)
        .execute(&s.db)
        .await?;
    Ok(Json(OkOut { ok: true }))
}

#[utoipa::path(get, operation_id = "listWikiSpaceGrants", path = "/wiki/spaces/{id}/grants", tag = "wiki",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<GrantOut>), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn list_grants(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<GrantOut>>> {
    require_wiki_space_role(&s.db, user.id, id, Role::Admin).await?;
    let rows = sqlx::query_as(
        "SELECT user_id, role FROM resource_grants WHERE resource_type = 'wiki_space' AND resource_id = $1",
    )
    .bind(id)
    .fetch_all(&s.db)
    .await?;
    Ok(Json(rows))
}

#[utoipa::path(put, operation_id = "putWikiSpaceGrant", path = "/wiki/spaces/{id}/grants/{user_id}", tag = "wiki",
    params(("id" = Uuid, Path), ("user_id" = Uuid, Path)), request_body = GrantBody,
    responses((status = 200, body = OkOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn put_grant(
    State(s): State<AppState>,
    user: AuthUser,
    Path((id, target)): Path<(Uuid, Uuid)>,
    Json(b): Json<GrantBody>,
) -> ApiResult<Json<OkOut>> {
    let scope = require_wiki_space_role(&s.db, user.id, id, Role::Admin).await?;
    check_grant_role(&b.role)?;
    if !is_project_member(&s.db, scope.project_id, target).await? {
        return Err(ApiError::BadRequest(
            "user is not a member of this project".into(),
        ));
    }
    sqlx::query("INSERT INTO resource_grants (resource_type, resource_id, user_id, role) VALUES ('wiki_space',$1,$2,$3)
                 ON CONFLICT (resource_type, resource_id, user_id) DO UPDATE SET role = EXCLUDED.role")
        .bind(id).bind(target).bind(&b.role).execute(&s.db).await?;
    Ok(Json(OkOut { ok: true }))
}

#[utoipa::path(delete, operation_id = "deleteWikiSpaceGrant", path = "/wiki/spaces/{id}/grants/{user_id}", tag = "wiki",
    params(("id" = Uuid, Path), ("user_id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn delete_grant(
    State(s): State<AppState>,
    user: AuthUser,
    Path((id, target)): Path<(Uuid, Uuid)>,
) -> ApiResult<Json<OkOut>> {
    require_wiki_space_role(&s.db, user.id, id, Role::Admin).await?;
    sqlx::query("DELETE FROM resource_grants WHERE resource_type = 'wiki_space' AND resource_id = $1 AND user_id = $2")
        .bind(id).bind(target).execute(&s.db).await?;
    Ok(Json(OkOut { ok: true }))
}

// ---- pages ---------------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
async fn insert_page(
    tx: &mut sqlx::PgConnection,
    id: Uuid,
    space: Uuid,
    parent: Option<Uuid>,
    title: &str,
    body: &Value,
    body_text: &str,
    kind: &str,
    position: f64,
    author: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO pages (id, space_id, parent_id, position, title, body, body_text, kind, created_by, updated_by)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$9)",
    )
    .bind(id)
    .bind(space)
    .bind(parent)
    .bind(position)
    .bind(title)
    .bind(body)
    .bind(body_text)
    .bind(kind)
    .bind(author)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO page_versions (page_id, version, title, body, author_id) VALUES ($1, 1, $2, $3, $4)",
    )
    .bind(id)
    .bind(title)
    .bind(body)
    .bind(author)
    .execute(&mut *tx)
    .await?;
    Ok(())
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct PageBrief {
    pub id: Uuid,
    /// The page's number in its space: its address is `/wiki/spaces/{key}/pages/{number}`.
    pub number: i32,
    pub parent_id: Option<Uuid>,
    pub title: String,
    pub kind: String,
    pub position: f64,
    pub has_children: bool,
    /// Viewing it is limited to some people.
    pub restricted: bool,
    pub updated_at: DateTime<Utc>,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ChildrenQuery {
    /// Children of this page; without it, the top level of the space.
    pub parent_id: Option<Uuid>,
}

/// One level of the page tree, in order. Pages the caller may not see are left out, and with
/// them everything below them.
#[utoipa::path(get, operation_id = "listWikiPages", path = "/wiki/spaces/{id}/pages", tag = "wiki",
    params(("id" = Uuid, Path), ChildrenQuery), responses((status = 200, body = Vec<PageBrief>), (status = 404)), security(("bearer" = [])))]
async fn list_pages(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Query(q): Query<ChildrenQuery>,
) -> ApiResult<Json<Vec<PageBrief>>> {
    list_pages_for(&s, user.id, id, q).await.map(Json)
}

pub(crate) async fn list_pages_for(
    s: &AppState,
    user_id: Uuid,
    id: Uuid,
    q: ChildrenQuery,
) -> ApiResult<Vec<PageBrief>> {
    let scope = match q.parent_id {
        Some(parent) => {
            let scope = require_page_role(&s.db, user_id, parent, Role::Viewer).await?;
            if scope.space_id != id {
                return Err(ApiError::NotFound);
            }
            scope
        }
        None => require_wiki_space_role(&s.db, user_id, id, Role::Viewer).await?,
    };
    let rows = sqlx::query_as(
        "SELECT p.id, p.number, p.parent_id, p.title, p.kind, p.position, p.updated_at,
                EXISTS (SELECT 1 FROM pages c WHERE c.parent_id = p.id AND c.deleted_at IS NULL) AS has_children,
                EXISTS (SELECT 1 FROM page_restrictions r WHERE r.page_id = p.id AND r.kind = 'view') AS restricted
           FROM pages p
          WHERE p.space_id = $1 AND p.parent_id IS NOT DISTINCT FROM $2 AND p.deleted_at IS NULL
            AND ($3 OR NOT EXISTS (SELECT 1 FROM page_restrictions r WHERE r.page_id = p.id AND r.kind = 'view')
                    OR EXISTS (SELECT 1 FROM page_restrictions r
                                WHERE r.page_id = p.id AND r.kind = 'view' AND r.user_id = $4))
          ORDER BY p.position, lower(p.title)
          LIMIT $5",
    )
    .bind(id)
    .bind(q.parent_id)
    .bind(scope.role >= Role::Admin)
    .bind(user_id)
    .bind(MAX_CHILDREN)
    .fetch_all(&s.db)
    .await?;
    Ok(rows)
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct PageRef {
    pub id: Uuid,
    pub number: i32,
    pub title: String,
}

#[derive(sqlx::FromRow)]
struct PageRow {
    id: Uuid,
    number: i32,
    space_id: Uuid,
    parent_id: Option<Uuid>,
    title: String,
    body: sqlx::types::Json<Value>,
    kind: String,
    version: i32,
    created_by: Option<Uuid>,
    updated_by: Option<Uuid>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Serialize, ToSchema)]
pub struct PageOut {
    pub id: Uuid,
    /// The page's number in its space, for its address.
    pub number: i32,
    pub space_id: Uuid,
    pub parent_id: Option<Uuid>,
    pub title: String,
    /// The page as a rich-text document.
    #[schema(value_type = Vec<Object>)]
    pub body: Value,
    pub kind: String,
    /// The current version number.
    pub version: i32,
    pub created_by: Option<Uuid>,
    pub updated_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// From the top of the space down to the parent, for breadcrumbs.
    pub ancestors: Vec<PageRef>,
    pub can_edit: bool,
    /// Can change restrictions, restore from the trash and manage the space.
    pub can_admin: bool,
    pub restricted: bool,
    /// Unpublished changes; only editors see them.
    pub draft: Option<PageDraft>,
}

/// What the editor has saved but not published yet.
#[derive(Serialize, ToSchema)]
pub struct PageDraft {
    #[schema(value_type = Vec<Object>)]
    pub body: Value,
    pub updated_by: Option<Uuid>,
    pub updated_at: DateTime<Utc>,
}

async fn page_out(s: &AppState, id: Uuid, scope: WikiScope) -> ApiResult<PageOut> {
    let p: PageRow = sqlx::query_as(
        "SELECT id, number, space_id, parent_id, title, body, kind, version, created_by, updated_by, created_at, updated_at
           FROM pages WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&s.db)
    .await?;
    let ancestors: Vec<PageRef> = sqlx::query_as(
        "WITH RECURSIVE chain AS (
             SELECT parent_id AS id, 1 AS depth FROM pages WHERE id = $1
             UNION ALL
             SELECT p.parent_id, c.depth + 1 FROM pages p JOIN chain c ON p.id = c.id
              WHERE c.id IS NOT NULL AND c.depth < 200
         )
         SELECT p.id, p.number, p.title FROM chain c JOIN pages p ON p.id = c.id ORDER BY c.depth DESC",
    )
    .bind(id)
    .fetch_all(&s.db)
    .await?;
    let restricted: (bool,) =
        sqlx::query_as("SELECT EXISTS (SELECT 1 FROM page_restrictions WHERE page_id = $1)")
            .bind(id)
            .fetch_one(&s.db)
            .await?;
    let draft: Option<(sqlx::types::Json<Value>, Option<Uuid>, DateTime<Utc>)> =
        if scope.role >= Role::Member {
            sqlx::query_as(
                "SELECT draft_body, draft_by, draft_at FROM pages
                  WHERE id = $1 AND draft_body IS NOT NULL",
            )
            .bind(id)
            .fetch_optional(&s.db)
            .await?
        } else {
            None
        };
    Ok(PageOut {
        id: p.id,
        number: p.number,
        space_id: p.space_id,
        parent_id: p.parent_id,
        title: p.title,
        body: p.body.0,
        kind: p.kind,
        version: p.version,
        created_by: p.created_by,
        updated_by: p.updated_by,
        created_at: p.created_at,
        updated_at: p.updated_at,
        ancestors,
        can_edit: scope.role >= Role::Member,
        can_admin: scope.role >= Role::Admin,
        restricted: restricted.0,
        draft: draft.map(|(body, updated_by, updated_at)| PageDraft {
            body: body.0,
            updated_by,
            updated_at,
        }),
    })
}

/// The position after the last child of `parent`.
async fn next_position(
    db: impl sqlx::PgExecutor<'_>,
    space: Uuid,
    parent: Option<Uuid>,
) -> Result<f64, sqlx::Error> {
    let (max,): (Option<f64>,) = sqlx::query_as(
        "SELECT max(position) FROM pages WHERE space_id = $1 AND parent_id IS NOT DISTINCT FROM $2 AND deleted_at IS NULL",
    )
    .bind(space)
    .bind(parent)
    .fetch_one(db)
    .await?;
    Ok(max.map_or(0.0, |m| m.floor() + 1.0))
}

#[derive(Deserialize, ToSchema)]
pub struct PageBody {
    pub title: String,
    /// Without it, the top level of the space.
    pub parent_id: Option<Uuid>,
    /// A rich-text document; an empty page without it.
    #[schema(value_type = Option<Vec<Object>>)]
    pub body: Option<Value>,
    /// `page` (default), `blog` or `folder`: a folder only holds other pages.
    pub kind: Option<String>,
}

#[utoipa::path(post, operation_id = "createWikiPage", path = "/wiki/spaces/{id}/pages", tag = "wiki",
    params(("id" = Uuid, Path)), request_body = PageBody,
    responses((status = 200, body = PageOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn create_page(
    State(s): State<AppState>,
    user: AuthUser,
    Path(space): Path<Uuid>,
    Json(b): Json<PageBody>,
) -> ApiResult<Json<PageOut>> {
    create_page_for(&s, user.id, space, b).await.map(Json)
}

pub(crate) async fn create_page_for(
    s: &AppState,
    user_id: Uuid,
    space: Uuid,
    b: PageBody,
) -> ApiResult<PageOut> {
    let scope = require_wiki_space_role(&s.db, user_id, space, Role::Member).await?;
    if let Some(parent) = b.parent_id {
        // Adding below a page needs to see it; it need not be editable.
        let ps = require_page_role(&s.db, user_id, parent, Role::Viewer).await?;
        if ps.space_id != space {
            return Err(ApiError::BadRequest("parent_id is in another space".into()));
        }
    }
    short(&b.title, 255, "title")?;
    let kind = b.kind.as_deref().unwrap_or("page");
    if !matches!(kind, "page" | "blog" | "folder") {
        return Err(ApiError::BadRequest(
            "kind must be page, blog or folder".into(),
        ));
    }
    let body = b.body.unwrap_or_else(empty_doc);
    let text = page_body(&body)?;
    let id = Uuid::new_v4();
    let mut tx = s.db.begin().await?;
    let position = next_position(&mut *tx, space, b.parent_id).await?;
    insert_page(
        &mut tx,
        id,
        space,
        b.parent_id,
        b.title.trim(),
        &body,
        &text,
        kind,
        position,
        user_id,
    )
    .await?;
    tx.commit().await?;
    page_out(s, id, scope).await
}

#[utoipa::path(get, operation_id = "getWikiPage", path = "/pages/{id}", tag = "wiki",
    params(("id" = Uuid, Path)), responses((status = 200, body = PageOut), (status = 404)), security(("bearer" = [])))]
async fn get_page(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<PageOut>> {
    get_page_for(&s, user.id, id).await.map(Json)
}

/// A page by its number in the space, as its address names it.
#[utoipa::path(get, operation_id = "getWikiPageByNumber", path = "/wiki/spaces/{id}/pages/by-number/{number}", tag = "wiki",
    params(("id" = Uuid, Path), ("number" = i32, Path)), responses((status = 200, body = PageOut), (status = 404)), security(("bearer" = [])))]
async fn get_page_by_number(
    State(s): State<AppState>,
    user: AuthUser,
    Path((space, number)): Path<(Uuid, i32)>,
) -> ApiResult<Json<PageOut>> {
    let id: Option<(Uuid,)> =
        sqlx::query_as("SELECT id FROM pages WHERE space_id = $1 AND number = $2")
            .bind(space)
            .bind(number)
            .fetch_optional(&s.db)
            .await?;
    let (id,) = id.ok_or(ApiError::NotFound)?;
    get_page_for(&s, user.id, id).await.map(Json)
}

pub(crate) async fn get_page_for(s: &AppState, user_id: Uuid, id: Uuid) -> ApiResult<PageOut> {
    let scope = require_page_role(&s.db, user_id, id, Role::Viewer).await?;
    page_out(s, id, scope).await
}

#[derive(Deserialize, ToSchema)]
pub struct PagePatch {
    pub title: Option<String>,
    #[schema(value_type = Option<Vec<Object>>)]
    pub body: Option<Value>,
    /// Describes the change; it also starts a new version.
    pub message: Option<String>,
    /// The editor's own save of the live document: keeps the editing session running.
    #[serde(default)]
    pub keep_collab: bool,
}

/// Saves the page. Saves of the same author within ten minutes are one version, unless a message
/// is given.
#[utoipa::path(patch, operation_id = "updateWikiPage", path = "/pages/{id}", tag = "wiki",
    params(("id" = Uuid, Path)), request_body = PagePatch,
    responses((status = 200, body = PageOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn update_page(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<PagePatch>,
) -> ApiResult<Json<PageOut>> {
    update_page_for(&s, user.id, id, b).await.map(Json)
}

pub(crate) async fn update_page_for(
    s: &AppState,
    user_id: Uuid,
    id: Uuid,
    b: PagePatch,
) -> ApiResult<PageOut> {
    let scope = require_page_role(&s.db, user_id, id, Role::Member).await?;
    if let Some(t) = &b.title {
        short(t, 255, "title")?;
    }
    let message = b.message.as_deref().map(str::trim).unwrap_or("");
    if message.chars().count() > 500 {
        return Err(ApiError::BadRequest("message is too long".into()));
    }
    let text = b.body.as_ref().map(page_body).transpose()?;
    if b.title.is_none() && b.body.is_none() {
        return page_out(s, id, scope).await;
    }
    save_version(
        s,
        id,
        user_id,
        b.title.as_deref().map(str::trim),
        b.body.as_ref().zip(text.as_deref()),
        message,
    )
    .await?;
    if b.body.is_some() && !b.keep_collab {
        collab::discard_page(s, id).await?;
    }
    page_out(s, id, scope).await
}

#[derive(Deserialize, ToSchema)]
pub struct PageDraftBody {
    /// The page as the editor has it now.
    #[schema(value_type = Vec<Object>)]
    pub body: Value,
}

/// Saves the editor's document as the page's draft. Readers keep the published page; a draft equal
/// to the published page is no draft.
#[utoipa::path(put, operation_id = "putWikiPageDraft", path = "/pages/{id}/draft", tag = "wiki",
    params(("id" = Uuid, Path)), request_body = PageDraftBody,
    responses((status = 200, body = PageOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn put_draft(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<PageDraftBody>,
) -> ApiResult<Json<PageOut>> {
    let scope = require_page_role(&s.db, user.id, id, Role::Member).await?;
    page_body(&b.body)?;
    let done = sqlx::query(
        "UPDATE pages
            SET draft_body = CASE WHEN body = $2 THEN NULL ELSE $2 END,
                draft_by   = CASE WHEN body = $2 THEN NULL ELSE $3 END,
                draft_at   = CASE WHEN body = $2 THEN NULL ELSE now() END
          WHERE id = $1 AND deleted_at IS NULL",
    )
    .bind(id)
    .bind(sqlx::types::Json(&b.body))
    .bind(user.id)
    .execute(&s.db)
    .await?;
    if done.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    Ok(Json(page_out(&s, id, scope).await?))
}

/// Throws the draft away: the page is as published again.
#[utoipa::path(delete, operation_id = "discardWikiPageDraft", path = "/pages/{id}/draft", tag = "wiki",
    params(("id" = Uuid, Path)), responses((status = 200, body = PageOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn discard_draft(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<PageOut>> {
    let scope = require_page_role(&s.db, user.id, id, Role::Member).await?;
    collab::discard_page(&s, id).await?;
    Ok(Json(page_out(&s, id, scope).await?))
}

#[derive(Serialize, ToSchema)]
pub struct MarkdownOut {
    pub title: String,
    /// The published page as Markdown.
    pub markdown: String,
}

/// The page as Markdown, for download.
#[utoipa::path(get, operation_id = "exportWikiPageMarkdown", path = "/pages/{id}/markdown", tag = "wiki",
    params(("id" = Uuid, Path)), responses((status = 200, body = MarkdownOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn export_markdown(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<MarkdownOut>> {
    require_page_role(&s.db, user.id, id, Role::Viewer).await?;
    let (title, body): (String, sqlx::types::Json<Value>) =
        sqlx::query_as("SELECT title, body FROM pages WHERE id = $1 AND deleted_at IS NULL")
            .bind(id)
            .fetch_optional(&s.db)
            .await?
            .ok_or(ApiError::NotFound)?;
    Ok(Json(MarkdownOut {
        markdown: format!("# {title}\n\n{}\n", rich::to_markdown(&body.0)),
        title,
    }))
}

#[derive(Deserialize, ToSchema)]
pub struct PublishBody {
    /// Describes the change; shown in the history.
    pub message: Option<String>,
}

/// Makes the draft the published page: a new version. Without a draft nothing happens.
#[utoipa::path(post, operation_id = "publishWikiPage", path = "/pages/{id}/publish", tag = "wiki",
    params(("id" = Uuid, Path)), request_body = PublishBody,
    responses((status = 200, body = PageOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn publish_page(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<PublishBody>,
) -> ApiResult<Json<PageOut>> {
    let scope = require_page_role(&s.db, user.id, id, Role::Member).await?;
    let message = b.message.as_deref().map(str::trim).unwrap_or("");
    if message.chars().count() > 500 {
        return Err(ApiError::BadRequest("message is too long".into()));
    }
    let draft: Option<(sqlx::types::Json<Value>,)> = sqlx::query_as(
        "SELECT draft_body FROM pages WHERE id = $1 AND deleted_at IS NULL AND draft_body IS NOT NULL",
    )
    .bind(id)
    .fetch_optional(&s.db)
    .await?;
    if let Some((body,)) = draft {
        let text = page_body(&body.0)?;
        save_version(&s, id, user.id, None, Some((&body.0, &text)), message).await?;
        // Only the draft that was published: a save that came in meanwhile stays.
        sqlx::query(
            "UPDATE pages SET draft_body = NULL, draft_by = NULL, draft_at = NULL
              WHERE id = $1 AND draft_body = $2",
        )
        .bind(id)
        .bind(&body)
        .execute(&s.db)
        .await?;
    }
    Ok(Json(page_out(&s, id, scope).await?))
}

/// Writes the page and its history: either a new version, or the author's latest one again when
/// it is recent and has no message.
async fn save_version(
    s: &AppState,
    id: Uuid,
    author: Uuid,
    title: Option<&str>,
    body: Option<(&Value, &str)>,
    message: &str,
) -> ApiResult<()> {
    let mut tx = s.db.begin().await?;
    let current: (i32, String, sqlx::types::Json<Value>) = sqlx::query_as(
        "SELECT version, title, body FROM pages WHERE id = $1 AND deleted_at IS NULL FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::NotFound)?;
    let (version, old_title, old_body) = current;
    let title = title.unwrap_or(&old_title).to_owned();
    if title == old_title && body.is_none_or(|(b, _)| *b == old_body.0) && message.is_empty() {
        return Ok(()); // nothing changed: no new version
    }
    let squash: Option<(i32,)> = if message.is_empty() {
        sqlx::query_as(
            "SELECT version FROM page_versions
              WHERE page_id = $1 AND version = $2 AND author_id = $3 AND message = ''
                AND created_at > now() - make_interval(mins => $4)",
        )
        .bind(id)
        .bind(version)
        .bind(author)
        .bind(SQUASH_MINUTES)
        .fetch_optional(&mut *tx)
        .await?
    } else {
        None
    };
    let body_json = body.map(|(b, _)| b.clone()).unwrap_or(old_body.0);
    let new_version = if squash.is_some() {
        version
    } else {
        version + 1
    };
    sqlx::query(
        "UPDATE pages SET title = $2, body = $3, body_text = COALESCE($4, body_text), version = $5,
                updated_by = $6, updated_at = now()
          WHERE id = $1",
    )
    .bind(id)
    .bind(&title)
    .bind(&body_json)
    .bind(body.map(|(_, t)| t))
    .bind(new_version)
    .bind(author)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO page_versions (page_id, version, title, body, author_id, message)
         VALUES ($1,$2,$3,$4,$5,$6)
         ON CONFLICT (page_id, version) DO UPDATE
            SET title = EXCLUDED.title, body = EXCLUDED.body, created_at = now()",
    )
    .bind(id)
    .bind(new_version)
    .bind(&title)
    .bind(&body_json)
    .bind(author)
    .bind(message)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Moves the page and everything below it to the trash.
#[utoipa::path(delete, operation_id = "deleteWikiPage", path = "/pages/{id}", tag = "wiki",
    params(("id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn delete_page(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    let scope = require_page_role(&s.db, user.id, id, Role::Member).await?;
    let home: (Option<Uuid>,) = sqlx::query_as("SELECT homepage_id FROM wiki_spaces WHERE id = $1")
        .bind(scope.space_id)
        .fetch_one(&s.db)
        .await?;
    if home.0 == Some(id) {
        return Err(ApiError::BadRequest(
            "the home page of a space cannot be deleted".into(),
        ));
    }
    // One timestamp for the whole subtree, so restoring brings back exactly what went together.
    sqlx::query(
        "WITH RECURSIVE sub AS (
             SELECT id FROM pages WHERE id = $1
             UNION ALL
             SELECT p.id FROM pages p JOIN sub ON p.parent_id = sub.id WHERE p.deleted_at IS NULL
         )
         UPDATE pages SET deleted_at = now() WHERE id IN (SELECT id FROM sub)",
    )
    .bind(id)
    .execute(&s.db)
    .await?;
    collab::discard_page(&s, id).await?;
    Ok(Json(OkOut { ok: true }))
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct TrashItem {
    pub id: Uuid,
    pub title: String,
    pub deleted_at: DateTime<Utc>,
}

/// Deleted pages of the space (the top of each deleted subtree), newest first. Admins only.
#[utoipa::path(get, operation_id = "listWikiTrash", path = "/wiki/spaces/{id}/trash", tag = "wiki",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<TrashItem>), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn trash(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<TrashItem>>> {
    require_wiki_space_role(&s.db, user.id, id, Role::Admin).await?;
    let rows = sqlx::query_as(
        "SELECT p.id, p.title, p.deleted_at FROM pages p
          LEFT JOIN pages parent ON parent.id = p.parent_id
          WHERE p.space_id = $1 AND p.deleted_at IS NOT NULL
            AND (parent.id IS NULL OR parent.deleted_at IS DISTINCT FROM p.deleted_at)
          ORDER BY p.deleted_at DESC LIMIT 500",
    )
    .bind(id)
    .fetch_all(&s.db)
    .await?;
    Ok(Json(rows))
}

/// Brings a deleted page back with everything that was deleted with it. If its parent is still in
/// the trash, it comes back at the top of the space.
#[utoipa::path(post, operation_id = "restoreWikiPage", path = "/pages/{id}/restore", tag = "wiki",
    params(("id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn restore_page(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    let row: Option<(Uuid, DateTime<Utc>, bool)> = sqlx::query_as(
        "SELECT p.space_id, p.deleted_at,
                p.parent_id IS NOT NULL AND NOT EXISTS (
                    SELECT 1 FROM pages parent WHERE parent.id = p.parent_id AND parent.deleted_at IS NULL)
           FROM pages p WHERE p.id = $1 AND p.deleted_at IS NOT NULL",
    )
    .bind(id)
    .fetch_optional(&s.db)
    .await?;
    let (space, at, orphan) = row.ok_or(ApiError::NotFound)?;
    require_wiki_space_role(&s.db, user.id, space, Role::Admin).await?;
    let mut tx = s.db.begin().await?;
    sqlx::query(
        "WITH RECURSIVE sub AS (
             SELECT id FROM pages WHERE id = $1
             UNION ALL
             SELECT p.id FROM pages p JOIN sub ON p.parent_id = sub.id WHERE p.deleted_at = $2
         )
         UPDATE pages SET deleted_at = NULL WHERE id IN (SELECT id FROM sub)",
    )
    .bind(id)
    .bind(at)
    .execute(&mut *tx)
    .await?;
    if orphan {
        let position = next_position(&mut *tx, space, None).await?;
        sqlx::query("UPDATE pages SET parent_id = NULL, position = $2 WHERE id = $1")
            .bind(id)
            .bind(position)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(Json(OkOut { ok: true }))
}

#[derive(Deserialize, ToSchema)]
pub struct MoveBody {
    /// The new parent; `null` for the top level of the space.
    pub parent_id: Option<Uuid>,
    /// Place it right before this sibling; without it, after the last one.
    pub before_id: Option<Uuid>,
}

/// Moves a page (with everything below it) under another parent of the same space, or reorders it.
#[utoipa::path(post, operation_id = "moveWikiPage", path = "/pages/{id}/move", tag = "wiki",
    params(("id" = Uuid, Path)), request_body = MoveBody,
    responses((status = 200, body = OkOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn move_page(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<MoveBody>,
) -> ApiResult<Json<OkOut>> {
    let scope = require_page_role(&s.db, user.id, id, Role::Member).await?;
    if let Some(parent) = b.parent_id {
        let ps = require_page_role(&s.db, user.id, parent, Role::Viewer).await?;
        if ps.space_id != scope.space_id {
            return Err(ApiError::BadRequest("parent_id is in another space".into()));
        }
        // Not below itself.
        let (cycle,): (bool,) = sqlx::query_as(
            "WITH RECURSIVE up AS (
                 SELECT id, parent_id, 0 AS depth FROM pages WHERE id = $1
                 UNION ALL
                 SELECT p.id, p.parent_id, u.depth + 1 FROM pages p JOIN up u ON p.id = u.parent_id
                  WHERE u.depth < 200
             )
             SELECT EXISTS (SELECT 1 FROM up WHERE id = $2)",
        )
        .bind(parent)
        .bind(id)
        .fetch_one(&s.db)
        .await?;
        if cycle {
            return Err(ApiError::BadRequest(
                "a page cannot be moved below itself".into(),
            ));
        }
    }
    let mut tx = s.db.begin().await?;
    let position = match b.before_id {
        None => next_position(&mut *tx, scope.space_id, b.parent_id).await?,
        Some(before) => {
            let row: Option<(f64,)> = sqlx::query_as(
                "SELECT position FROM pages WHERE id = $1 AND space_id = $2
                    AND parent_id IS NOT DISTINCT FROM $3 AND deleted_at IS NULL AND id <> $4",
            )
            .bind(before)
            .bind(scope.space_id)
            .bind(b.parent_id)
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
            let (at,) = row.ok_or_else(|| {
                ApiError::BadRequest("before_id is not a sibling at the target".into())
            })?;
            let (prev,): (Option<f64>,) = sqlx::query_as(
                "SELECT max(position) FROM pages WHERE space_id = $1 AND parent_id IS NOT DISTINCT FROM $2
                    AND deleted_at IS NULL AND position < $3 AND id <> $4",
            )
            .bind(scope.space_id)
            .bind(b.parent_id)
            .bind(at)
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
            let mid = (prev.unwrap_or(at - 1.0) + at) / 2.0;
            if mid <= prev.unwrap_or(f64::MIN) || mid >= at {
                // Positions ran out of room between these two: number the siblings afresh.
                sqlx::query(
                    "UPDATE pages p SET position = n.rn * 1024 FROM (
                         SELECT id, row_number() OVER (ORDER BY position, lower(title)) AS rn FROM pages
                          WHERE space_id = $1 AND parent_id IS NOT DISTINCT FROM $2 AND deleted_at IS NULL
                     ) n WHERE p.id = n.id",
                )
                .bind(scope.space_id)
                .bind(b.parent_id)
                .execute(&mut *tx)
                .await?;
                let (at,): (f64,) = sqlx::query_as("SELECT position FROM pages WHERE id = $1")
                    .bind(before)
                    .fetch_one(&mut *tx)
                    .await?;
                at - 512.0
            } else {
                mid
            }
        }
    };
    sqlx::query("UPDATE pages SET parent_id = $2, position = $3, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(b.parent_id)
        .bind(position)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(OkOut { ok: true }))
}

// ---- versions ------------------------------------------------------------------------------

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct VersionBrief {
    pub version: i32,
    pub title: String,
    pub author_id: Option<Uuid>,
    pub author_name: Option<String>,
    pub message: String,
    pub created_at: DateTime<Utc>,
}

#[utoipa::path(get, operation_id = "listWikiPageVersions", path = "/pages/{id}/versions", tag = "wiki",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<VersionBrief>), (status = 404)), security(("bearer" = [])))]
async fn list_versions(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<VersionBrief>>> {
    require_page_role(&s.db, user.id, id, Role::Viewer).await?;
    let rows = sqlx::query_as(
        "SELECT v.version, v.title, v.author_id, u.first_name || ' ' || u.last_name AS author_name,
                v.message, v.created_at
           FROM page_versions v LEFT JOIN users u ON u.id = v.author_id
          WHERE v.page_id = $1 ORDER BY v.version DESC LIMIT $2",
    )
    .bind(id)
    .bind(MAX_VERSIONS)
    .fetch_all(&s.db)
    .await?;
    Ok(Json(rows))
}

#[derive(Serialize, ToSchema)]
pub struct VersionOut {
    pub version: i32,
    pub title: String,
    #[schema(value_type = Vec<Object>)]
    pub body: Value,
    pub author_id: Option<Uuid>,
    pub message: String,
    pub created_at: DateTime<Utc>,
}

/// Title, body, author, message and time of a stored version.
type VersionRow = (
    String,
    sqlx::types::Json<Value>,
    Option<Uuid>,
    String,
    DateTime<Utc>,
);

#[utoipa::path(get, operation_id = "getWikiPageVersion", path = "/pages/{id}/versions/{version}", tag = "wiki",
    params(("id" = Uuid, Path), ("version" = i32, Path)), responses((status = 200, body = VersionOut), (status = 404)), security(("bearer" = [])))]
async fn get_version(
    State(s): State<AppState>,
    user: AuthUser,
    Path((id, version)): Path<(Uuid, i32)>,
) -> ApiResult<Json<VersionOut>> {
    require_page_role(&s.db, user.id, id, Role::Viewer).await?;
    let row: Option<VersionRow> =
        sqlx::query_as(
            "SELECT title, body, author_id, message, created_at FROM page_versions WHERE page_id = $1 AND version = $2",
        )
        .bind(id)
        .bind(version)
        .fetch_optional(&s.db)
        .await?;
    let (title, body, author_id, message, created_at) = row.ok_or(ApiError::NotFound)?;
    Ok(Json(VersionOut {
        version,
        title,
        body: body.0,
        author_id,
        message,
        created_at,
    }))
}

/// Makes an older version the current one, as a new version (history is never rewritten).
#[utoipa::path(post, operation_id = "restoreWikiPageVersion", path = "/pages/{id}/versions/{version}/restore", tag = "wiki",
    params(("id" = Uuid, Path), ("version" = i32, Path)), responses((status = 200, body = PageOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn restore_version(
    State(s): State<AppState>,
    user: AuthUser,
    Path((id, version)): Path<(Uuid, i32)>,
) -> ApiResult<Json<PageOut>> {
    let scope = require_page_role(&s.db, user.id, id, Role::Member).await?;
    let row: Option<(String, sqlx::types::Json<Value>)> =
        sqlx::query_as("SELECT title, body FROM page_versions WHERE page_id = $1 AND version = $2")
            .bind(id)
            .bind(version)
            .fetch_optional(&s.db)
            .await?;
    let (title, body) = row.ok_or(ApiError::NotFound)?;
    let text = rich::to_markdown(&body.0);
    save_version(
        &s,
        id,
        user.id,
        Some(&title),
        Some((&body.0, &text)),
        &format!("Restored version {version}"),
    )
    .await?;
    collab::discard_page(&s, id).await?;
    Ok(Json(page_out(&s, id, scope).await?))
}

// ---- restrictions --------------------------------------------------------------------------

#[derive(Serialize, Deserialize, ToSchema)]
pub struct Restrictions {
    /// Only these people can see the page and everything below it. Empty: no restriction.
    pub view: Vec<Uuid>,
    /// Only these people can change the page. Empty: no restriction.
    pub edit: Vec<Uuid>,
}

#[utoipa::path(get, operation_id = "getWikiPageRestrictions", path = "/pages/{id}/restrictions", tag = "wiki",
    params(("id" = Uuid, Path)), responses((status = 200, body = Restrictions), (status = 404)), security(("bearer" = [])))]
async fn get_restrictions(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Restrictions>> {
    require_page_role(&s.db, user.id, id, Role::Viewer).await?;
    let rows: Vec<(String, Uuid)> =
        sqlx::query_as("SELECT kind, user_id FROM page_restrictions WHERE page_id = $1")
            .bind(id)
            .fetch_all(&s.db)
            .await?;
    let pick = |k: &str| rows.iter().filter(|r| r.0 == k).map(|r| r.1).collect();
    Ok(Json(Restrictions {
        view: pick("view"),
        edit: pick("edit"),
    }))
}

/// Replaces the restrictions. Whoever sets a restriction stays on it (nobody locks themselves
/// out); only members of the project can be listed.
#[utoipa::path(put, operation_id = "putWikiPageRestrictions", path = "/pages/{id}/restrictions", tag = "wiki",
    params(("id" = Uuid, Path)), request_body = Restrictions,
    responses((status = 200, body = Restrictions), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn put_restrictions(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(mut b): Json<Restrictions>,
) -> ApiResult<Json<Restrictions>> {
    let scope = require_page_role(&s.db, user.id, id, Role::Member).await?;
    for list in [&mut b.view, &mut b.edit] {
        list.sort();
        list.dedup();
        if list.len() > 500 {
            return Err(ApiError::BadRequest("too many people".into()));
        }
        if !list.is_empty() && !list.contains(&user.id) {
            list.push(user.id);
        }
    }
    let wanted: Vec<Uuid> = b.view.iter().chain(&b.edit).copied().collect();
    let (members,): (i64,) = sqlx::query_as(
        "SELECT count(DISTINCT user_id) FROM project_members WHERE project_id = $1 AND user_id = ANY($2)",
    )
    .bind(scope.project_id)
    .bind(&wanted)
    .fetch_one(&s.db)
    .await?;
    let distinct = {
        let mut w = wanted.clone();
        w.sort();
        w.dedup();
        w.len() as i64
    };
    if members != distinct {
        return Err(ApiError::BadRequest(
            "only members of this project can be listed".into(),
        ));
    }
    let mut tx = s.db.begin().await?;
    sqlx::query("DELETE FROM page_restrictions WHERE page_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    for (kind, list) in [("view", &b.view), ("edit", &b.edit)] {
        sqlx::query(
            "INSERT INTO page_restrictions (page_id, kind, user_id) SELECT $1, $2, unnest($3::uuid[])",
        )
        .bind(id)
        .bind(kind)
        .bind(list)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(Json(b))
}

// ---- search --------------------------------------------------------------------------------

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SearchQuery {
    /// Words to find; may be left out when `label` is given.
    #[serde(default)]
    pub q: String,
    /// Only this space.
    pub space_id: Option<Uuid>,
    /// Only pages with this label.
    pub label: Option<String>,
    /// Only pages whose title contains this text (folders included); `q` may then be left out.
    pub title: Option<String>,
    /// Only pages this person created or last changed.
    pub contributor: Option<Uuid>,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct SearchHit {
    pub id: Uuid,
    pub number: i32,
    pub space_id: Uuid,
    pub title: String,
    /// `page`, `blog` or `folder`.
    pub kind: String,
    /// A short excerpt around the match, plain text.
    pub excerpt: String,
    pub updated_at: DateTime<Utc>,
}

const MAX_HITS: usize = 20;

/// Full-text search over the pages the caller can see, best matches first.
#[utoipa::path(get, operation_id = "searchWiki", path = "/workspaces/{id}/wiki/search", tag = "wiki",
    params(("id" = Uuid, Path), SearchQuery), responses((status = 200, body = Vec<SearchHit>), (status = 400), (status = 404)), security(("bearer" = [])))]
async fn search(
    State(s): State<AppState>,
    user: AuthUser,
    Path(wid): Path<Uuid>,
    Query(q): Query<SearchQuery>,
) -> ApiResult<Json<Vec<SearchHit>>> {
    search_for(&s, user.id, wid, q).await.map(Json)
}

pub(crate) async fn search_for(
    s: &AppState,
    user_id: Uuid,
    wid: Uuid,
    q: SearchQuery,
) -> ApiResult<Vec<SearchHit>> {
    let project = require_workspace_role(&s.db, user_id, wid, Role::Viewer).await?;
    let (role, restricted) = require_membership(&s.db, user_id, project, Role::Viewer).await?;
    let text = q.q.trim();
    let label = q
        .label
        .as_deref()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_lowercase);
    let title = q
        .title
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(|t| {
            format!(
                "%{}%",
                t.replace('\\', "\\\\")
                    .replace('%', "\\%")
                    .replace('_', "\\_")
            )
        });
    if text.chars().count() > 200
        || q.title.as_deref().is_some_and(|t| t.chars().count() > 200)
        || (text.is_empty() && label.is_none() && title.is_none())
    {
        return Err(ApiError::BadRequest(
            "q must be 1-200 characters, or a label or a title must be given".into(),
        ));
    }
    // With words: ranked full-text matches with an excerpt around them. With a label only: the
    // labelled pages, most recently changed first.
    let (matched, excerpt, order) = if text.is_empty() {
        ("TRUE", "left(p.body_text, 200)", "p.updated_at DESC")
    } else {
        (
            "p.search @@ websearch_to_tsquery('simple', $2)",
            "ts_headline('simple', left(p.body_text, 20000), websearch_to_tsquery('simple', $2),
                         'StartSel=\"\", StopSel=\"\", MaxWords=30, MinWords=10')",
            "ts_rank(p.search, websearch_to_tsquery('simple', $2)) DESC, p.updated_at DESC",
        )
    };
    // Candidates from the spaces the caller can open; page restrictions are checked one by one
    // below, so a few more are fetched than shown.
    let candidates: Vec<SearchHit> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT p.id, p.number, p.space_id, p.title, p.kind, p.updated_at, {excerpt} AS excerpt
           FROM pages p JOIN wiki_spaces ws ON ws.id = p.space_id
          WHERE ws.workspace_id = $1 AND ws.deleted_at IS NULL AND p.deleted_at IS NULL
            AND ($3::uuid IS NULL OR p.space_id = $3)
            AND {matched} AND ($2 = $2)
            AND ($8::text IS NOT NULL OR p.kind <> 'folder')
            AND ($8::text IS NULL OR p.title ILIKE $8)
            AND ($9::uuid IS NULL OR p.created_by = $9 OR p.updated_by = $9)
            AND ($7::text IS NULL OR EXISTS (
                    SELECT 1 FROM page_labels l WHERE l.page_id = p.id AND l.label = $7))
            AND ($4 OR (ws.access_type = 'public' AND NOT $5)
                 OR EXISTS (SELECT 1 FROM resource_grants g WHERE g.resource_type = 'wiki_space'
                             AND g.resource_id = ws.id AND g.user_id = $6))
          ORDER BY {order}
          LIMIT 60"
    )))
    .bind(wid)
    .bind(text)
    .bind(q.space_id)
    .bind(role >= Role::Admin)
    .bind(restricted)
    .bind(user_id)
    .bind(label)
    .bind(title)
    .bind(q.contributor)
    .fetch_all(&s.db)
    .await?;
    let mut hits = Vec::with_capacity(MAX_HITS);
    for hit in candidates {
        if hits.len() == MAX_HITS {
            break;
        }
        if require_page_role(&s.db, user_id, hit.id, Role::Viewer)
            .await
            .is_ok()
        {
            hits.push(hit);
        }
    }
    Ok(hits)
}

// ---- live editing --------------------------------------------------------------------------

/// Live editing of a page body: the same protocol as `syncCollab` for issue fields.
#[utoipa::path(post, operation_id = "syncWikiPage", path = "/pages/{id}/collab/sync", tag = "wiki",
    params(("id" = Uuid, Path)), request_body = SyncBody,
    responses((status = 200, body = SyncOut), (status = 400), (status = 403), (status = 404), (status = 409)), security(("bearer" = [])))]
async fn page_sync(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<SyncBody>,
) -> ApiResult<Json<SyncOut>> {
    let writes = b.update.is_some() || b.seed.is_some();
    let min = if writes { Role::Member } else { Role::Viewer };
    require_page_role(&s.db, user.id, id, min).await?;
    collab::sync_doc(&s, user.id, DocKey::Page(id), b)
        .await
        .map(Json)
}

/// Updates, resets and presence of the other editors of a page, as server-sent events.
#[utoipa::path(get, operation_id = "wikiPageEvents", path = "/pages/{id}/collab/events", tag = "wiki",
    params(("id" = Uuid, Path)), responses((status = 200, description = "text/event-stream"), (status = 404)), security(("bearer" = [])))]
async fn page_events(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<impl axum::response::IntoResponse> {
    require_page_role(&s.db, user.id, id, Role::Viewer).await?;
    let permit = s
        .hub
        .open_stream(user.id)
        .ok_or(ApiError::TooManyRequests)?;
    let db = s.db.clone();
    // Losing access to the page (a new restriction, removed from the space) ends the stream.
    let allowed = move || {
        let db = db.clone();
        async move {
            still_valid(&db, &user).await
                && require_page_role(&db, user.id, id, Role::Viewer)
                    .await
                    .is_ok()
        }
    };
    Ok(collab::doc_events(&s, DocKey::Page(id), permit, allowed))
}

/// Tells the other editors of the page where the caller is. Relayed, never stored.
#[utoipa::path(post, operation_id = "wikiPagePresence", path = "/pages/{id}/collab/presence", tag = "wiki",
    params(("id" = Uuid, Path)), request_body = PresenceBody,
    responses((status = 200, body = OkOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn page_presence(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<PresenceBody>,
) -> ApiResult<Json<OkOut>> {
    require_page_role(&s.db, user.id, id, Role::Member).await?;
    collab::publish_presence(&s, user.id, DocKey::Page(id), b).await?;
    Ok(Json(OkOut { ok: true }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_short_capitals() {
        for ok in ["ENG", "HR2", "AB", "ABCDEFGHIJ"] {
            assert!(check_key(ok).is_ok(), "{ok}");
        }
        for bad in ["E", "eng", "2EN", "ENG-1", "ABCDEFGHIJK", "ÄBC", ""] {
            assert!(check_key(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn page_bodies_use_the_page_bounds() {
        let many: Vec<Value> = (0..6000)
            .map(|i| serde_json::json!({"type": "p", "children": [{"text": format!("line {i}")}]}))
            .collect();
        let doc = serde_json::Value::Array(many);
        let text = page_body(&doc).unwrap();
        assert!(text.starts_with("line 0\n\nline 1"));
        assert!(
            page_body(&serde_json::json!([{"type": "script", "children": [{"text": ""}]}]))
                .is_err()
        );
    }
}
