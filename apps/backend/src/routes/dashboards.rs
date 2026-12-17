//! Dashboards: pages of widgets that put a question to the issues in the query language. The
//! widgets are stored with the dashboard; the numbers are asked for when it is shown, so they
//! always follow what the reader may see. A widget's query is checked when it is saved.

use axum::{
    extract::{Path, State},
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{types::Json as SqlJson, Postgres, QueryBuilder};
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use super::OkOut;
use crate::{
    domain::query,
    error::{ApiError, ApiResult},
    security::auth::AuthUser,
    security::authz::{
        require_membership, require_role, require_workspace_role, require_workspace_scoped,
        visible_cards_sql, Role,
    },
    state::AppState,
    util::short,
};

const MAX_DASHBOARDS: i64 = 50;
const MAX_WIDGETS: usize = 24;
const KINDS: [&str; 4] = ["count", "breakdown", "list", "goals"];
const GROUPS: [&str; 5] = ["status", "type", "list", "component", "release"];

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_dashboards, create_dashboard))
        .routes(routes!(update_dashboard, delete_dashboard))
        .routes(routes!(issue_stats))
}

#[derive(Serialize, Deserialize, ToSchema, Clone)]
pub struct Widget {
    /// Assigned when empty.
    #[serde(default)]
    pub id: String,
    /// `count`, `breakdown`, `list` or `goals`.
    pub kind: String,
    pub title: String,
    /// The query of a `count`, `breakdown` or `list` widget.
    #[serde(default)]
    pub query: String,
    /// For a `breakdown`: `status`, `type`, `list`, `component` or `release`.
    #[serde(default)]
    pub group_by: Option<String>,
    /// Takes the full width.
    #[serde(default)]
    pub wide: bool,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct DashboardOut {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub name: String,
    pub owner_id: Option<Uuid>,
    #[schema(value_type = Vec<Widget>)]
    pub widgets: SqlJson<Vec<Widget>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

const COLS: &str = "id, workspace_id, name, owner_id, widgets, created_at, updated_at";

async fn row(s: &AppState, id: Uuid) -> ApiResult<DashboardOut> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLS} FROM dashboards WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&s.db)
    .await?
    .ok_or(ApiError::NotFound)
}

#[utoipa::path(get, operation_id = "listDashboards", path = "/workspaces/{id}/dashboards", tag = "dashboards",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<DashboardOut>), (status = 404)), security(("bearer" = [])))]
async fn list_dashboards(
    State(s): State<AppState>,
    user: AuthUser,
    Path(wid): Path<Uuid>,
) -> ApiResult<Json<Vec<DashboardOut>>> {
    require_workspace_role(&s.db, user.id, wid, Role::Viewer).await?;
    Ok(Json(
        sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {COLS} FROM dashboards WHERE workspace_id = $1 ORDER BY created_at LIMIT {MAX_DASHBOARDS}"
        )))
        .bind(wid)
        .fetch_all(&s.db)
        .await?,
    ))
}

#[derive(Deserialize, ToSchema)]
pub struct DashboardBody {
    pub name: Option<String>,
    pub widgets: Option<Vec<Widget>>,
}

/// Checks the widgets and gives each an id; every new or changed query has to compile for the
/// caller. A query already `stored` stays as it is, so a tile that has stopped working (its
/// component was removed, say) does not keep the others from being edited.
async fn check_widgets(
    s: &AppState,
    user: &AuthUser,
    project: Uuid,
    widgets: Vec<Widget>,
    stored: &[Widget],
) -> ApiResult<Vec<Widget>> {
    if widgets.len() > MAX_WIDGETS {
        return Err(ApiError::BadRequest("too many widgets".into()));
    }
    let cat = query::catalog_for(&s.db, user.id, project).await?;
    let mut out = Vec::with_capacity(widgets.len());
    for mut w in widgets {
        if !KINDS.contains(&w.kind.as_str()) {
            return Err(ApiError::BadRequest("unknown widget kind".into()));
        }
        short(&w.title, 100, "title")?;
        if w.query.chars().count() > 2000 {
            return Err(ApiError::BadRequest("query too long".into()));
        }
        if w.kind == "breakdown" && !w.group_by.as_deref().is_some_and(|g| GROUPS.contains(&g)) {
            return Err(ApiError::BadRequest(
                "a breakdown needs a valid group_by".into(),
            ));
        }
        if w.kind != "breakdown" {
            w.group_by = None;
        }
        if w.kind == "goals" {
            w.query.clear();
        } else if !stored.iter().any(|s| s.id == w.id && s.query == w.query) {
            query::compile(&cat, &w.query)?;
        }
        if w.id.is_empty() || w.id.len() > 40 {
            w.id = Uuid::new_v4().to_string();
        }
        out.push(w);
    }
    Ok(out)
}

#[utoipa::path(post, operation_id = "createDashboard", path = "/workspaces/{id}/dashboards", tag = "dashboards",
    params(("id" = Uuid, Path)), request_body = DashboardBody,
    responses((status = 200, body = DashboardOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn create_dashboard(
    State(s): State<AppState>,
    user: AuthUser,
    Path(wid): Path<Uuid>,
    Json(b): Json<DashboardBody>,
) -> ApiResult<Json<DashboardOut>> {
    let project = require_workspace_role(&s.db, user.id, wid, Role::Member).await?;
    let name = b
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .ok_or_else(|| ApiError::BadRequest("name is required".into()))?;
    short(name, 100, "name")?;
    let widgets = check_widgets(&s, &user, project, b.widgets.unwrap_or_default(), &[]).await?;
    let (n,): (i64,) = sqlx::query_as("SELECT count(*) FROM dashboards WHERE workspace_id = $1")
        .bind(wid)
        .fetch_one(&s.db)
        .await?;
    if n >= MAX_DASHBOARDS {
        return Err(ApiError::BadRequest("too many dashboards".into()));
    }
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO dashboards (id, workspace_id, name, owner_id, widgets) VALUES ($1,$2,$3,$4,$5)",
    )
    .bind(id)
    .bind(wid)
    .bind(name)
    .bind(user.id)
    .bind(SqlJson(widgets))
    .execute(&s.db)
    .await?;
    row(&s, id).await.map(Json)
}

#[utoipa::path(patch, operation_id = "updateDashboard", path = "/dashboards/{id}", tag = "dashboards",
    params(("id" = Uuid, Path)), request_body = DashboardBody,
    responses((status = 200, body = DashboardOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn update_dashboard(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<DashboardBody>,
) -> ApiResult<Json<DashboardOut>> {
    let scope = require_workspace_scoped(&s.db, user.id, "dashboards", id, Role::Member).await?;
    if b.name.as_deref().is_some_and(|n| n.trim().is_empty()) {
        return Err(ApiError::BadRequest("name is required".into()));
    }
    if let Some(n) = &b.name {
        short(n.trim(), 100, "name")?;
    }
    let widgets = match b.widgets {
        Some(w) => {
            let stored = row(&s, id).await?.widgets.0;
            Some(check_widgets(&s, &user, scope.project_id, w, &stored).await?)
        }
        None => None,
    };
    sqlx::query(
        "UPDATE dashboards SET name = COALESCE($2, name), widgets = COALESCE($3, widgets), updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(b.name.as_deref().map(str::trim))
    .bind(widgets.map(SqlJson))
    .execute(&s.db)
    .await?;
    row(&s, id).await.map(Json)
}

#[utoipa::path(delete, operation_id = "deleteDashboard", path = "/dashboards/{id}", tag = "dashboards",
    params(("id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn delete_dashboard(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    let scope = require_workspace_scoped(&s.db, user.id, "dashboards", id, Role::Member).await?;
    // Members may tidy up their own; everything else is for admins.
    let (owner,): (Option<Uuid>,) = sqlx::query_as("SELECT owner_id FROM dashboards WHERE id = $1")
        .bind(id)
        .fetch_one(&s.db)
        .await?;
    if owner != Some(user.id) {
        require_role(&s.db, user.id, scope.project_id, Role::Admin).await?;
    }
    sqlx::query("DELETE FROM dashboards WHERE id = $1")
        .bind(id)
        .execute(&s.db)
        .await?;
    Ok(Json(OkOut { ok: true }))
}

#[derive(Deserialize, ToSchema)]
pub struct StatsBody {
    pub query: String,
    /// `status`, `type`, `list`, `component` or `release`.
    pub group_by: String,
}

#[derive(sqlx::FromRow)]
struct Row {
    label: Option<String>,
    count: i64,
    total: i64,
}

#[derive(Serialize, ToSchema)]
pub struct Bucket {
    /// `null` for the issues without a value.
    pub label: Option<String>,
    pub count: i64,
}

#[derive(Serialize, ToSchema)]
pub struct StatsOut {
    pub buckets: Vec<Bucket>,
    pub total: i64,
}

/// How the issues a query finds divide up, largest group first (at most 20 groups).
#[utoipa::path(post, operation_id = "issueStats", path = "/projects/{id}/issues/stats", tag = "query",
    params(("id" = Uuid, Path)), request_body = StatsBody,
    responses((status = 200, body = StatsOut), (status = 400), (status = 404)), security(("bearer" = [])))]
async fn issue_stats(
    State(s): State<AppState>,
    user: AuthUser,
    Path(project_id): Path<Uuid>,
    Json(b): Json<StatsBody>,
) -> ApiResult<Json<StatsOut>> {
    let (role, _) = require_membership(&s.db, user.id, project_id, Role::Viewer).await?;
    let label = match b.group_by.as_str() {
        "status" => "SELECT st.name FROM card_lists cl JOIN list_stages st ON st.id = cl.list_stage_id WHERE cl.card_id = c.id",
        "type" => "SELECT t.name FROM card_types t WHERE t.id = c.card_type_id",
        "list" => "SELECT l.name FROM card_lists cl JOIN lists l ON l.id = cl.list_id WHERE cl.card_id = c.id",
        "component" => "SELECT k.name FROM card_components cc JOIN components k ON k.id = cc.component_id WHERE cc.card_id = c.id",
        "release" => "SELECT r.name FROM card_releases cr JOIN releases r ON r.id = cr.release_id WHERE cr.card_id = c.id",
        _ => return Err(ApiError::BadRequest("unknown group_by".into())),
    };
    let cat = query::catalog_for(&s.db, user.id, project_id).await?;
    let compiled = query::compile(&cat, &b.query)?;
    // The matching issues once, so an issue in several groups still counts once in the total.
    let mut qb =
        QueryBuilder::<Postgres>::new("WITH m AS MATERIALIZED (SELECT c.id FROM cards c WHERE ");
    qb.push_bind(role >= Role::Admin)
        .push("::bool IS NOT NULL AND ")
        .push_bind(user.id)
        .push("::uuid IS NOT NULL AND c.deleted_at IS NULL AND c.workspace_id = ANY(")
        .push_bind(cat.workspaces.iter().map(|w| w.id).collect::<Vec<_>>())
        .push(") AND ")
        .push(visible_cards_sql("c", 1, 2));
    if let Some(cond) = compiled.condition {
        qb.push(" AND ");
        cond.render(&mut qb);
    }
    qb.push(format!(
        ") SELECT g.label, count(*) AS count, (SELECT count(*) FROM m) AS total
            FROM m JOIN cards c ON c.id = m.id LEFT JOIN LATERAL ({label}) g(label) ON true
           GROUP BY g.label ORDER BY count(*) DESC, g.label LIMIT 20"
    ));
    let mut tx = s.db.begin().await?;
    sqlx::query("SET LOCAL statement_timeout = '10s'")
        .execute(&mut *tx)
        .await?;
    let rows: Vec<Row> = qb.build_query_as().fetch_all(&mut *tx).await?;
    tx.commit().await?;
    let total = rows.first().map_or(0, |r| r.total);
    let buckets = rows
        .into_iter()
        .map(|r| Bucket {
            label: r.label,
            count: r.count,
        })
        .collect();
    Ok(Json(StatsOut { buckets, total }))
}
