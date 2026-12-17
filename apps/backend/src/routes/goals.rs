//! Goals of a project: an outcome with an owner, a due date and a status the owner keeps up to
//! date. Progress comes from the linked issues (the ones the reader may see), never typed in.

use axum::{
    extract::{Path, State},
    Json,
};
use chrono::{DateTime, NaiveDate, Utc};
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
        require_role, require_workspace_role, require_workspace_scoped, visible_cards_sql, Role,
    },
    state::AppState,
    util::short,
};

const MAX_GOALS: i64 = 200;
const MAX_ISSUES: usize = 500;
const STATUSES: [&str; 4] = ["on_track", "at_risk", "off_track", "achieved"];

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_goals, create_goal))
        .routes(routes!(update_goal, delete_goal))
        .routes(routes!(goal_issues, put_goal_issues))
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct GoalOut {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub name: String,
    pub description: String,
    pub owner_id: Option<Uuid>,
    pub owner_name: Option<String>,
    pub due_date: Option<NaiveDate>,
    /// `on_track`, `at_risk`, `off_track` or `achieved`.
    pub status: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// Linked issues the caller may see.
    pub issue_count: i64,
    /// Of those, the ones in a completed stage.
    pub done_count: i64,
}

/// `$2` is the admin flag and `$3` the caller.
fn cols() -> String {
    let vis = visible_cards_sql("c", 2, 3);
    format!(
        "g.id, g.workspace_id, g.name, g.description, g.owner_id, g.due_date, g.status, g.created_at, g.updated_at,
         (SELECT u.first_name || ' ' || u.last_name FROM users u WHERE u.id = g.owner_id) AS owner_name,
         (SELECT count(*) FROM goal_cards gc JOIN cards c ON c.id = gc.card_id AND c.deleted_at IS NULL
           WHERE gc.goal_id = g.id AND {vis}) AS issue_count,
         (SELECT count(*) FROM goal_cards gc JOIN cards c ON c.id = gc.card_id AND c.deleted_at IS NULL
           WHERE gc.goal_id = g.id AND {vis}
             AND EXISTS (SELECT 1 FROM card_lists cl JOIN list_stages st ON st.id = cl.list_stage_id
                          WHERE cl.card_id = c.id AND st.is_completed)) AS done_count"
    )
}

async fn load(s: &AppState, user: &AuthUser, id: Uuid, admin: bool) -> ApiResult<GoalOut> {
    let sql = format!("SELECT {} FROM goals g WHERE g.id = $1", cols());
    sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(admin)
        .bind(user.id)
        .fetch_optional(&s.db)
        .await?
        .ok_or(ApiError::NotFound)
}

#[utoipa::path(get, operation_id = "listGoals", path = "/workspaces/{id}/goals", tag = "goals",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<GoalOut>), (status = 404)), security(("bearer" = [])))]
async fn list_goals(
    State(s): State<AppState>,
    user: AuthUser,
    Path(wid): Path<Uuid>,
) -> ApiResult<Json<Vec<GoalOut>>> {
    let project = require_workspace_role(&s.db, user.id, wid, Role::Viewer).await?;
    let role = require_role(&s.db, user.id, project, Role::Viewer).await?;
    // Open goals first, by due date; achieved ones last.
    let sql = format!(
        "SELECT {} FROM goals g WHERE g.workspace_id = $1
          ORDER BY (g.status = 'achieved'), g.due_date NULLS LAST, g.created_at LIMIT {MAX_GOALS}",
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
pub struct GoalBody {
    pub name: Option<String>,
    pub description: Option<String>,
    /// A member of the project; with `clear_owner` the owner is removed.
    pub owner_id: Option<Uuid>,
    #[serde(default)]
    pub clear_owner: bool,
    pub due_date: Option<NaiveDate>,
    #[serde(default)]
    pub clear_due_date: bool,
    pub status: Option<String>,
}

fn check(b: &GoalBody) -> ApiResult<()> {
    if let Some(n) = &b.name {
        short(n, 150, "name")?;
    }
    if b.description
        .as_deref()
        .is_some_and(|d| d.chars().count() > 4000)
    {
        return Err(ApiError::BadRequest("description too long".into()));
    }
    if b.status.as_deref().is_some_and(|x| !STATUSES.contains(&x)) {
        return Err(ApiError::BadRequest("unknown status".into()));
    }
    Ok(())
}

async fn check_owner(s: &AppState, project: Uuid, owner: Option<Uuid>) -> ApiResult<()> {
    let Some(owner) = owner else { return Ok(()) };
    let ok: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM project_members WHERE project_id = $1 AND user_id = $2)",
    )
    .bind(project)
    .bind(owner)
    .fetch_one(&s.db)
    .await?;
    if ok {
        Ok(())
    } else {
        Err(ApiError::BadRequest(
            "the owner is not in this project".into(),
        ))
    }
}

#[utoipa::path(post, operation_id = "createGoal", path = "/workspaces/{id}/goals", tag = "goals",
    params(("id" = Uuid, Path)), request_body = GoalBody,
    responses((status = 200, body = GoalOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn create_goal(
    State(s): State<AppState>,
    user: AuthUser,
    Path(wid): Path<Uuid>,
    Json(b): Json<GoalBody>,
) -> ApiResult<Json<GoalOut>> {
    let project = require_workspace_role(&s.db, user.id, wid, Role::Member).await?;
    let role = require_role(&s.db, user.id, project, Role::Viewer).await?;
    check(&b)?;
    let name = b
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .ok_or_else(|| ApiError::BadRequest("name is required".into()))?;
    check_owner(&s, project, b.owner_id).await?;
    let (n,): (i64,) = sqlx::query_as("SELECT count(*) FROM goals WHERE workspace_id = $1")
        .bind(wid)
        .fetch_one(&s.db)
        .await?;
    if n >= MAX_GOALS {
        return Err(ApiError::BadRequest("too many goals".into()));
    }
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO goals (id, workspace_id, name, description, owner_id, due_date, status)
         VALUES ($1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(id)
    .bind(wid)
    .bind(name)
    .bind(b.description.as_deref().unwrap_or("").trim())
    .bind(b.owner_id.or(Some(user.id)))
    .bind(b.due_date)
    .bind(b.status.as_deref().unwrap_or("on_track"))
    .execute(&s.db)
    .await?;
    load(&s, &user, id, role >= Role::Admin).await.map(Json)
}

#[utoipa::path(patch, operation_id = "updateGoal", path = "/goals/{id}", tag = "goals",
    params(("id" = Uuid, Path)), request_body = GoalBody,
    responses((status = 200, body = GoalOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn update_goal(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<GoalBody>,
) -> ApiResult<Json<GoalOut>> {
    let scope = require_workspace_scoped(&s.db, user.id, "goals", id, Role::Member).await?;
    let role = require_role(&s.db, user.id, scope.project_id, Role::Viewer).await?;
    check(&b)?;
    if b.name.as_deref().is_some_and(|n| n.trim().is_empty()) {
        return Err(ApiError::BadRequest("name is required".into()));
    }
    check_owner(&s, scope.project_id, b.owner_id).await?;
    sqlx::query(
        "UPDATE goals SET name = COALESCE($2, name), description = COALESCE($3, description),
                owner_id = CASE WHEN $5 THEN NULL ELSE COALESCE($4, owner_id) END,
                due_date = CASE WHEN $7 THEN NULL ELSE COALESCE($6, due_date) END,
                status = COALESCE($8, status), updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(b.name.as_deref().map(str::trim))
    .bind(b.description.as_deref().map(str::trim))
    .bind(b.owner_id)
    .bind(b.clear_owner)
    .bind(b.due_date)
    .bind(b.clear_due_date)
    .bind(b.status.as_deref())
    .execute(&s.db)
    .await?;
    load(&s, &user, id, role >= Role::Admin).await.map(Json)
}

#[utoipa::path(delete, operation_id = "deleteGoal", path = "/goals/{id}", tag = "goals",
    params(("id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn delete_goal(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    require_workspace_scoped(&s.db, user.id, "goals", id, Role::Admin).await?;
    sqlx::query("DELETE FROM goals WHERE id = $1")
        .bind(id)
        .execute(&s.db)
        .await?;
    Ok(Json(OkOut { ok: true }))
}

#[derive(Serialize, ToSchema)]
pub struct GoalIssues {
    pub issues: Vec<CardOut>,
    /// Those of them in a completed stage.
    pub done: Vec<Uuid>,
}

#[utoipa::path(get, operation_id = "listGoalIssues", path = "/goals/{id}/issues", tag = "goals",
    params(("id" = Uuid, Path)), responses((status = 200, body = GoalIssues), (status = 404)), security(("bearer" = [])))]
async fn goal_issues(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<GoalIssues>> {
    let scope = require_workspace_scoped(&s.db, user.id, "goals", id, Role::Viewer).await?;
    let role = require_role(&s.db, user.id, scope.project_id, Role::Viewer).await?;
    let vis = visible_cards_sql("c", 2, 3);
    let sql = format!(
        "SELECT {CARD_COLS} FROM cards c JOIN goal_cards gc ON gc.card_id = c.id AND gc.goal_id = $1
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
    Ok(Json(GoalIssues { issues, done }))
}

#[derive(Deserialize, ToSchema)]
pub struct GoalIssueIds {
    pub card_ids: Vec<Uuid>,
}

/// Replaces the linked issues. Issues the caller cannot see stay linked: they are not theirs to
/// remove.
#[utoipa::path(put, operation_id = "putGoalIssues", path = "/goals/{id}/issues", tag = "goals",
    params(("id" = Uuid, Path)), request_body = GoalIssueIds,
    responses((status = 200, body = OkOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn put_goal_issues(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<GoalIssueIds>,
) -> ApiResult<Json<OkOut>> {
    let scope = require_workspace_scoped(&s.db, user.id, "goals", id, Role::Member).await?;
    let role = require_role(&s.db, user.id, scope.project_id, Role::Viewer).await?;
    let mut ids = b.card_ids;
    ids.sort();
    ids.dedup();
    if ids.len() > MAX_ISSUES {
        return Err(ApiError::BadRequest("too many issues".into()));
    }
    let vis = visible_cards_sql("c", 2, 3);
    let sql = format!(
        "SELECT count(*) FROM cards c WHERE c.id = ANY($1) AND c.workspace_id = $4 AND c.deleted_at IS NULL AND {vis}"
    );
    let (found,): (i64,) = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(&ids)
        .bind(role >= Role::Admin)
        .bind(user.id)
        .bind(scope.workspace_id)
        .fetch_one(&s.db)
        .await?;
    if found as usize != ids.len() {
        return Err(ApiError::BadRequest("unknown issue".into()));
    }
    let vis_del = visible_cards_sql("c", 2, 3);
    let mut tx = s.db.begin().await?;
    // Only the links to issues the caller can see are replaced.
    let del = format!(
        "DELETE FROM goal_cards gc USING cards c WHERE gc.goal_id = $1 AND c.id = gc.card_id AND {vis_del}"
    );
    sqlx::query(sqlx::AssertSqlSafe(del))
        .bind(id)
        .bind(role >= Role::Admin)
        .bind(user.id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO goal_cards (goal_id, card_id) SELECT $1, unnest($2::uuid[]) ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(&ids)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE goals SET updated_at = now() WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(OkOut { ok: true }))
}
