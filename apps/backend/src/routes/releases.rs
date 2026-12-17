//! Releases of a project: planned and shipped versions, and the issues that belong to them.
//!
//! * A release has a name, optional start and due dates, and is either open or released.
//! * An issue can be in several releases. Counts and lists only include issues the reader may see.
//! * Releasing a release can carry its unfinished issues over to another one in the same step, so
//!   nothing is left behind in a version that has shipped.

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
        require_card_role, require_role, require_workspace_role, require_workspace_scoped,
        visible_cards_sql, Role,
    },
    state::AppState,
    util::short,
};

const MAX_RELEASES: i64 = 500;
const MAX_PER_CARD: usize = 20;

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_releases, create_release))
        .routes(routes!(update_release, delete_release))
        .routes(routes!(release_issues))
        .routes(routes!(ship_release))
        .routes(routes!(get_card_releases, put_card_releases))
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct ReleaseOut {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub name: String,
    pub description: String,
    pub starts_on: Option<NaiveDate>,
    pub due_on: Option<NaiveDate>,
    /// Set once the release has shipped.
    pub released_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    /// Issues in the release the caller may see.
    pub issue_count: i64,
    /// Of those, the ones in a completed stage.
    pub done_count: i64,
}

/// The columns of a release with its counts; `$2` is the admin flag and `$3` the caller.
fn cols() -> String {
    let vis = visible_cards_sql("c", 2, 3);
    format!(
        "r.id, r.workspace_id, r.name, r.description, r.starts_on, r.due_on, r.released_at, r.created_at,
         (SELECT count(*) FROM card_releases cr JOIN cards c ON c.id = cr.card_id AND c.deleted_at IS NULL
           WHERE cr.release_id = r.id AND {vis}) AS issue_count,
         (SELECT count(*) FROM card_releases cr JOIN cards c ON c.id = cr.card_id AND c.deleted_at IS NULL
           WHERE cr.release_id = r.id AND {vis}
             AND EXISTS (SELECT 1 FROM card_lists cl JOIN list_stages st ON st.id = cl.list_stage_id
                          WHERE cl.card_id = c.id AND st.is_completed)) AS done_count"
    )
}

async fn load(s: &AppState, user: &AuthUser, id: Uuid, admin: bool) -> ApiResult<ReleaseOut> {
    let sql = format!("SELECT {} FROM releases r WHERE r.id = $1", cols());
    sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(admin)
        .bind(user.id)
        .fetch_optional(&s.db)
        .await?
        .ok_or(ApiError::NotFound)
}

#[utoipa::path(get, operation_id = "listReleases", path = "/workspaces/{id}/releases", tag = "releases",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<ReleaseOut>), (status = 404)), security(("bearer" = [])))]
async fn list_releases(
    State(s): State<AppState>,
    user: AuthUser,
    Path(wid): Path<Uuid>,
) -> ApiResult<Json<Vec<ReleaseOut>>> {
    let project = require_workspace_role(&s.db, user.id, wid, Role::Viewer).await?;
    let role = require_role(&s.db, user.id, project, Role::Viewer).await?;
    // Open releases first, by due date; shipped ones after, the latest first.
    // Placeholders: $1 workspace, $2 admin, $3 caller (as `cols` expects).
    let sql = format!(
        "SELECT {} FROM releases r WHERE r.workspace_id = $1
          ORDER BY (r.released_at IS NOT NULL), CASE WHEN r.released_at IS NULL THEN r.due_on END NULLS LAST,
                   r.released_at DESC, r.created_at LIMIT {MAX_RELEASES}",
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
pub struct ReleaseBody {
    pub name: Option<String>,
    pub description: Option<String>,
    pub starts_on: Option<NaiveDate>,
    pub due_on: Option<NaiveDate>,
    /// With a patch: remove the start date (otherwise an absent one keeps it).
    #[serde(default)]
    pub clear_starts_on: bool,
    #[serde(default)]
    pub clear_due_on: bool,
}

fn check(b: &ReleaseBody) -> ApiResult<()> {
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

#[utoipa::path(post, operation_id = "createRelease", path = "/workspaces/{id}/releases", tag = "releases",
    params(("id" = Uuid, Path)), request_body = ReleaseBody,
    responses((status = 200, body = ReleaseOut), (status = 400), (status = 403), (status = 404), (status = 409)), security(("bearer" = [])))]
async fn create_release(
    State(s): State<AppState>,
    user: AuthUser,
    Path(wid): Path<Uuid>,
    Json(b): Json<ReleaseBody>,
) -> ApiResult<Json<ReleaseOut>> {
    let project = require_workspace_role(&s.db, user.id, wid, Role::Member).await?;
    let role = require_role(&s.db, user.id, project, Role::Viewer).await?;
    check(&b)?;
    let name = b
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .ok_or_else(|| ApiError::BadRequest("name is required".into()))?;
    if let (Some(a), Some(z)) = (b.starts_on, b.due_on) {
        if a > z {
            return Err(ApiError::BadRequest(
                "the start is after the due date".into(),
            ));
        }
    }
    let (n,): (i64,) = sqlx::query_as("SELECT count(*) FROM releases WHERE workspace_id = $1")
        .bind(wid)
        .fetch_one(&s.db)
        .await?;
    if n >= MAX_RELEASES {
        return Err(ApiError::BadRequest("too many releases".into()));
    }
    let id = Uuid::new_v4();
    // A second release with the same name (any case) is a conflict, by the unique index.
    sqlx::query(
        "INSERT INTO releases (id, workspace_id, name, description, starts_on, due_on)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(id)
    .bind(wid)
    .bind(name)
    .bind(b.description.as_deref().unwrap_or("").trim())
    .bind(b.starts_on)
    .bind(b.due_on)
    .execute(&s.db)
    .await?;
    load(&s, &user, id, role >= Role::Admin).await.map(Json)
}

#[utoipa::path(patch, operation_id = "updateRelease", path = "/releases/{id}", tag = "releases",
    params(("id" = Uuid, Path)), request_body = ReleaseBody,
    responses((status = 200, body = ReleaseOut), (status = 400), (status = 403), (status = 404), (status = 409)), security(("bearer" = [])))]
async fn update_release(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<ReleaseBody>,
) -> ApiResult<Json<ReleaseOut>> {
    let scope = require_workspace_scoped(&s.db, user.id, "releases", id, Role::Member).await?;
    let role = require_role(&s.db, user.id, scope.project_id, Role::Viewer).await?;
    check(&b)?;
    if b.name.as_deref().is_some_and(|n| n.trim().is_empty()) {
        return Err(ApiError::BadRequest("name is required".into()));
    }
    let (cur_start, cur_due): (Option<NaiveDate>, Option<NaiveDate>) =
        sqlx::query_as("SELECT starts_on, due_on FROM releases WHERE id = $1")
            .bind(id)
            .fetch_one(&s.db)
            .await?;
    let starts = if b.clear_starts_on {
        None
    } else {
        b.starts_on.or(cur_start)
    };
    let due = if b.clear_due_on {
        None
    } else {
        b.due_on.or(cur_due)
    };
    if let (Some(a), Some(z)) = (starts, due) {
        if a > z {
            return Err(ApiError::BadRequest(
                "the start is after the due date".into(),
            ));
        }
    }
    sqlx::query(
        "UPDATE releases SET name = COALESCE($2, name), description = COALESCE($3, description),
                starts_on = $4, due_on = $5 WHERE id = $1",
    )
    .bind(id)
    .bind(b.name.as_deref().map(str::trim))
    .bind(b.description.as_deref().map(str::trim))
    .bind(starts)
    .bind(due)
    .execute(&s.db)
    .await?;
    load(&s, &user, id, role >= Role::Admin).await.map(Json)
}

#[utoipa::path(delete, operation_id = "deleteRelease", path = "/releases/{id}", tag = "releases",
    params(("id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn delete_release(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    require_workspace_scoped(&s.db, user.id, "releases", id, Role::Admin).await?;
    sqlx::query("DELETE FROM releases WHERE id = $1")
        .bind(id)
        .execute(&s.db)
        .await?;
    Ok(Json(OkOut { ok: true }))
}

#[derive(Serialize, ToSchema)]
pub struct ReleaseIssues {
    /// The issues of the release the caller may see.
    pub issues: Vec<CardOut>,
    /// Those of them in a completed stage.
    pub done: Vec<Uuid>,
}

#[utoipa::path(get, operation_id = "listReleaseIssues", path = "/releases/{id}/issues", tag = "releases",
    params(("id" = Uuid, Path)), responses((status = 200, body = ReleaseIssues), (status = 404)), security(("bearer" = [])))]
async fn release_issues(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ReleaseIssues>> {
    let scope = require_workspace_scoped(&s.db, user.id, "releases", id, Role::Viewer).await?;
    let role = require_role(&s.db, user.id, scope.project_id, Role::Viewer).await?;
    let vis = visible_cards_sql("c", 2, 3);
    let sql = format!(
        "SELECT {CARD_COLS} FROM cards c JOIN card_releases cr ON cr.card_id = c.id AND cr.release_id = $1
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
    Ok(Json(ReleaseIssues { issues, done }))
}

#[derive(Deserialize, ToSchema)]
pub struct ShipBody {
    /// Where the unfinished issues go (another open release of the project); without it they stay.
    pub carry_over_to: Option<Uuid>,
    /// `false` takes the release back (it is open again).
    #[serde(default = "yes")]
    pub shipped: bool,
}

fn yes() -> bool {
    true
}

/// Marks the release as shipped now (or open again), and carries its unfinished issues over.
#[utoipa::path(post, operation_id = "shipRelease", path = "/releases/{id}/ship", tag = "releases",
    params(("id" = Uuid, Path)), request_body = ShipBody,
    responses((status = 200, body = ReleaseOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn ship_release(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<ShipBody>,
) -> ApiResult<Json<ReleaseOut>> {
    let scope = require_workspace_scoped(&s.db, user.id, "releases", id, Role::Member).await?;
    let role = require_role(&s.db, user.id, scope.project_id, Role::Viewer).await?;
    let mut tx = s.db.begin().await?;
    if b.shipped {
        if let Some(target) = b.carry_over_to {
            if target == id {
                return Err(ApiError::BadRequest("cannot carry over to itself".into()));
            }
            let open: Option<(Uuid,)> = sqlx::query_as(
                "SELECT id FROM releases WHERE id = $1 AND workspace_id = $2 AND released_at IS NULL",
            )
            .bind(target)
            .bind(scope.workspace_id)
            .fetch_optional(&mut *tx)
            .await?;
            if open.is_none() {
                return Err(ApiError::BadRequest("that release is not open".into()));
            }
            // Unfinished issues move; finished ones stay as the record of what shipped.
            sqlx::query(
                "INSERT INTO card_releases (card_id, release_id)
                 SELECT cr.card_id, $2 FROM card_releases cr
                  WHERE cr.release_id = $1
                    AND NOT EXISTS (SELECT 1 FROM card_lists cl JOIN list_stages st ON st.id = cl.list_stage_id
                                     WHERE cl.card_id = cr.card_id AND st.is_completed)
                 ON CONFLICT DO NOTHING",
            )
            .bind(id)
            .bind(target)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "DELETE FROM card_releases cr WHERE cr.release_id = $1
                    AND NOT EXISTS (SELECT 1 FROM card_lists cl JOIN list_stages st ON st.id = cl.list_stage_id
                                     WHERE cl.card_id = cr.card_id AND st.is_completed)",
            )
            .bind(id)
            .execute(&mut *tx)
            .await?;
        }
        sqlx::query("UPDATE releases SET released_at = COALESCE(released_at, now()) WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    } else {
        sqlx::query("UPDATE releases SET released_at = NULL WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    load(&s, &user, id, role >= Role::Admin).await.map(Json)
}

#[derive(Serialize, Deserialize, ToSchema)]
pub struct CardReleases {
    pub release_ids: Vec<Uuid>,
}

#[utoipa::path(get, operation_id = "getCardReleases", path = "/cards/{id}/releases", tag = "releases",
    params(("id" = Uuid, Path)), responses((status = 200, body = CardReleases), (status = 404)), security(("bearer" = [])))]
async fn get_card_releases(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<CardReleases>> {
    require_card_role(&s.db, user.id, id, Role::Viewer).await?;
    let release_ids = sqlx::query_scalar(
        "SELECT cr.release_id FROM card_releases cr JOIN releases r ON r.id = cr.release_id
          WHERE cr.card_id = $1 ORDER BY r.created_at",
    )
    .bind(id)
    .fetch_all(&s.db)
    .await?;
    Ok(Json(CardReleases { release_ids }))
}

/// Replaces the releases of an issue (they must belong to the issue's project).
#[utoipa::path(put, operation_id = "putCardReleases", path = "/cards/{id}/releases", tag = "releases",
    params(("id" = Uuid, Path)), request_body = CardReleases,
    responses((status = 200, body = CardReleases), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn put_card_releases(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<CardReleases>,
) -> ApiResult<Json<CardReleases>> {
    let scope = require_card_role(&s.db, user.id, id, Role::Member).await?;
    let mut ids = b.release_ids;
    ids.sort();
    ids.dedup();
    if ids.len() > MAX_PER_CARD {
        return Err(ApiError::BadRequest("too many releases".into()));
    }
    let (found,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM releases WHERE id = ANY($1) AND workspace_id = $2")
            .bind(&ids)
            .bind(scope.workspace_id)
            .fetch_one(&s.db)
            .await?;
    if found as usize != ids.len() {
        return Err(ApiError::BadRequest("unknown release".into()));
    }
    let mut tx = s.db.begin().await?;
    sqlx::query("DELETE FROM card_releases WHERE card_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO card_releases (card_id, release_id) SELECT $1, unnest($2::uuid[])")
        .bind(id)
        .bind(&ids)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(CardReleases { release_ids: ids }))
}
