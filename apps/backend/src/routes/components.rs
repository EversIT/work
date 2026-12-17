//! Components of a project: the parts of the product that issues belong to, each with an optional
//! lead. An issue can be in several. Counts and lists only include issues the reader may see.

use axum::{
    extract::{Path, State},
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use super::cards::{CardOut, CARD_COLS};
use super::OkOut;
use crate::{
    error::{ApiError, ApiResult},
    security::auth::AuthUser,
    security::authz::{
        require_card_role, require_role, require_workspace_role, require_workspace_scoped,
        visible_cards_sql, Role,
    },
    state::AppState,
    util::short,
};

const MAX_COMPONENTS: i64 = 500;
const MAX_PER_CARD: usize = 20;

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_components, create_component))
        .routes(routes!(update_component, delete_component))
        .routes(routes!(component_issues))
        .routes(routes!(get_card_components, put_card_components))
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct ComponentOut {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub name: String,
    pub description: String,
    pub lead_id: Option<Uuid>,
    pub lead_name: Option<String>,
    pub created_at: DateTime<Utc>,
    /// Issues in the component the caller may see.
    pub issue_count: i64,
    /// Of those, the ones in a completed stage.
    pub done_count: i64,
}

/// `$2` is the admin flag and `$3` the caller.
fn cols() -> String {
    let vis = visible_cards_sql("c", 2, 3);
    format!(
        "k.id, k.workspace_id, k.name, k.description, k.lead_id, k.created_at,
         (SELECT u.first_name || ' ' || u.last_name FROM users u WHERE u.id = k.lead_id) AS lead_name,
         (SELECT count(*) FROM card_components cc JOIN cards c ON c.id = cc.card_id AND c.deleted_at IS NULL
           WHERE cc.component_id = k.id AND {vis}) AS issue_count,
         (SELECT count(*) FROM card_components cc JOIN cards c ON c.id = cc.card_id AND c.deleted_at IS NULL
           WHERE cc.component_id = k.id AND {vis}
             AND EXISTS (SELECT 1 FROM card_lists cl JOIN list_stages st ON st.id = cl.list_stage_id
                          WHERE cl.card_id = c.id AND st.is_completed)) AS done_count"
    )
}

async fn load(s: &AppState, user: &AuthUser, id: Uuid, admin: bool) -> ApiResult<ComponentOut> {
    let sql = format!("SELECT {} FROM components k WHERE k.id = $1", cols());
    sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(admin)
        .bind(user.id)
        .fetch_optional(&s.db)
        .await?
        .ok_or(ApiError::NotFound)
}

#[utoipa::path(get, operation_id = "listComponents", path = "/workspaces/{id}/components", tag = "components",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<ComponentOut>), (status = 404)), security(("bearer" = [])))]
async fn list_components(
    State(s): State<AppState>,
    user: AuthUser,
    Path(wid): Path<Uuid>,
) -> ApiResult<Json<Vec<ComponentOut>>> {
    let project = require_workspace_role(&s.db, user.id, wid, Role::Viewer).await?;
    let role = require_role(&s.db, user.id, project, Role::Viewer).await?;
    let sql = format!(
        "SELECT {} FROM components k WHERE k.workspace_id = $1 ORDER BY lower(k.name) LIMIT {MAX_COMPONENTS}",
        cols()
    );
    Ok(Json(
        sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(wid)
            .bind(role >= Role::Admin)
            .bind(user.id)
            .fetch_all(&s.db)
            .await?,
    ))
}

#[derive(Deserialize, ToSchema)]
pub struct ComponentBody {
    pub name: Option<String>,
    pub description: Option<String>,
    /// A member of the project; `null` with `clear_lead` removes the lead.
    pub lead_id: Option<Uuid>,
    #[serde(default)]
    pub clear_lead: bool,
}

fn check(b: &ComponentBody) -> ApiResult<()> {
    if let Some(n) = &b.name {
        short(n, 100, "name")?;
    }
    if b.description
        .as_deref()
        .is_some_and(|d| d.chars().count() > 2000)
    {
        return Err(ApiError::BadRequest("description too long".into()));
    }
    Ok(())
}

/// The lead has to be somebody of the project, or the field would name a stranger.
async fn check_lead(s: &AppState, project: Uuid, lead: Option<Uuid>) -> ApiResult<()> {
    let Some(lead) = lead else { return Ok(()) };
    let ok: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM project_members WHERE project_id = $1 AND user_id = $2)",
    )
    .bind(project)
    .bind(lead)
    .fetch_one(&s.db)
    .await?;
    if ok {
        Ok(())
    } else {
        Err(ApiError::BadRequest(
            "the lead is not in this project".into(),
        ))
    }
}

#[utoipa::path(post, operation_id = "createComponent", path = "/workspaces/{id}/components", tag = "components",
    params(("id" = Uuid, Path)), request_body = ComponentBody,
    responses((status = 200, body = ComponentOut), (status = 400), (status = 403), (status = 404), (status = 409)), security(("bearer" = [])))]
async fn create_component(
    State(s): State<AppState>,
    user: AuthUser,
    Path(wid): Path<Uuid>,
    Json(b): Json<ComponentBody>,
) -> ApiResult<Json<ComponentOut>> {
    let project = require_workspace_role(&s.db, user.id, wid, Role::Member).await?;
    let role = require_role(&s.db, user.id, project, Role::Viewer).await?;
    check(&b)?;
    let name = b
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .ok_or_else(|| ApiError::BadRequest("name is required".into()))?;
    check_lead(&s, project, b.lead_id).await?;
    let (n,): (i64,) = sqlx::query_as("SELECT count(*) FROM components WHERE workspace_id = $1")
        .bind(wid)
        .fetch_one(&s.db)
        .await?;
    if n >= MAX_COMPONENTS {
        return Err(ApiError::BadRequest("too many components".into()));
    }
    let id = Uuid::new_v4();
    // The same name in any case is a conflict, by the unique index.
    sqlx::query(
        "INSERT INTO components (id, workspace_id, name, description, lead_id) VALUES ($1,$2,$3,$4,$5)",
    )
    .bind(id)
    .bind(wid)
    .bind(name)
    .bind(b.description.as_deref().unwrap_or("").trim())
    .bind(b.lead_id)
    .execute(&s.db)
    .await?;
    load(&s, &user, id, role >= Role::Admin).await.map(Json)
}

#[utoipa::path(patch, operation_id = "updateComponent", path = "/components/{id}", tag = "components",
    params(("id" = Uuid, Path)), request_body = ComponentBody,
    responses((status = 200, body = ComponentOut), (status = 400), (status = 403), (status = 404), (status = 409)), security(("bearer" = [])))]
async fn update_component(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<ComponentBody>,
) -> ApiResult<Json<ComponentOut>> {
    let scope = require_workspace_scoped(&s.db, user.id, "components", id, Role::Member).await?;
    let role = require_role(&s.db, user.id, scope.project_id, Role::Viewer).await?;
    check(&b)?;
    if b.name.as_deref().is_some_and(|n| n.trim().is_empty()) {
        return Err(ApiError::BadRequest("name is required".into()));
    }
    check_lead(&s, scope.project_id, b.lead_id).await?;
    sqlx::query(
        "UPDATE components SET name = COALESCE($2, name), description = COALESCE($3, description),
                lead_id = CASE WHEN $5 THEN NULL ELSE COALESCE($4, lead_id) END WHERE id = $1",
    )
    .bind(id)
    .bind(b.name.as_deref().map(str::trim))
    .bind(b.description.as_deref().map(str::trim))
    .bind(b.lead_id)
    .bind(b.clear_lead)
    .execute(&s.db)
    .await?;
    load(&s, &user, id, role >= Role::Admin).await.map(Json)
}

#[utoipa::path(delete, operation_id = "deleteComponent", path = "/components/{id}", tag = "components",
    params(("id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn delete_component(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    require_workspace_scoped(&s.db, user.id, "components", id, Role::Admin).await?;
    sqlx::query("DELETE FROM components WHERE id = $1")
        .bind(id)
        .execute(&s.db)
        .await?;
    Ok(Json(OkOut { ok: true }))
}

#[derive(Serialize, ToSchema)]
pub struct ComponentIssues {
    pub issues: Vec<CardOut>,
    /// Those of them in a completed stage.
    pub done: Vec<Uuid>,
}

#[utoipa::path(get, operation_id = "listComponentIssues", path = "/components/{id}/issues", tag = "components",
    params(("id" = Uuid, Path)), responses((status = 200, body = ComponentIssues), (status = 404)), security(("bearer" = [])))]
async fn component_issues(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ComponentIssues>> {
    let scope = require_workspace_scoped(&s.db, user.id, "components", id, Role::Viewer).await?;
    let role = require_role(&s.db, user.id, scope.project_id, Role::Viewer).await?;
    let vis = visible_cards_sql("c", 2, 3);
    let sql = format!(
        "SELECT {CARD_COLS} FROM cards c JOIN card_components cc ON cc.card_id = c.id AND cc.component_id = $1
          WHERE c.deleted_at IS NULL AND {vis} ORDER BY c.number LIMIT 1000"
    );
    let issues: Vec<CardOut> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(role >= Role::Admin)
        .bind(user.id)
        .fetch_all(&s.db)
        .await?;
    let ids: Vec<Uuid> = issues.iter().map(|c| c.id).collect();
    let done: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT cl.card_id FROM card_lists cl JOIN list_stages st ON st.id = cl.list_stage_id
          WHERE cl.card_id = ANY($1) AND st.is_completed",
    )
    .bind(&ids)
    .fetch_all(&s.db)
    .await?;
    Ok(Json(ComponentIssues { issues, done }))
}

#[derive(Serialize, Deserialize, ToSchema)]
pub struct CardComponents {
    pub component_ids: Vec<Uuid>,
}

#[utoipa::path(get, operation_id = "getCardComponents", path = "/cards/{id}/components", tag = "components",
    params(("id" = Uuid, Path)), responses((status = 200, body = CardComponents), (status = 404)), security(("bearer" = [])))]
async fn get_card_components(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<CardComponents>> {
    require_card_role(&s.db, user.id, id, Role::Viewer).await?;
    let component_ids = sqlx::query_scalar(
        "SELECT cc.component_id FROM card_components cc JOIN components k ON k.id = cc.component_id
          WHERE cc.card_id = $1 ORDER BY lower(k.name)",
    )
    .bind(id)
    .fetch_all(&s.db)
    .await?;
    Ok(Json(CardComponents { component_ids }))
}

/// Replaces the components of an issue (they must belong to the issue's project).
#[utoipa::path(put, operation_id = "putCardComponents", path = "/cards/{id}/components", tag = "components",
    params(("id" = Uuid, Path)), request_body = CardComponents,
    responses((status = 200, body = CardComponents), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn put_card_components(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<CardComponents>,
) -> ApiResult<Json<CardComponents>> {
    let scope = require_card_role(&s.db, user.id, id, Role::Member).await?;
    let mut ids = b.component_ids;
    ids.sort();
    ids.dedup();
    if ids.len() > MAX_PER_CARD {
        return Err(ApiError::BadRequest("too many components".into()));
    }
    let (found,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM components WHERE id = ANY($1) AND workspace_id = $2")
            .bind(&ids)
            .bind(scope.workspace_id)
            .fetch_one(&s.db)
            .await?;
    if found as usize != ids.len() {
        return Err(ApiError::BadRequest("unknown component".into()));
    }
    let mut tx = s.db.begin().await?;
    sqlx::query("DELETE FROM card_components WHERE card_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO card_components (card_id, component_id) SELECT $1, unnest($2::uuid[])",
    )
    .bind(id)
    .bind(&ids)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(CardComponents { component_ids: ids }))
}
