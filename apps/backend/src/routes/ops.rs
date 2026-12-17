//! Operations set-up of a workspace: teams, on-call schedules (rotations, overrides), escalation
//! policies and integrations. Reading needs membership; changing needs a workspace admin.

use axum::{
    extract::{Path, Query, State},
    Json,
};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use super::OkOut;
use crate::{
    error::{ApiError, ApiResult},
    security::{
        auth::{hash_token, random_token, AuthUser},
        authz::Role,
    },
    services::ops::{check_people, oncall, ops_access, ops_scoped, schedule_parts, valid_priority},
    state::AppState,
    util::short,
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_teams, create_team))
        .routes(routes!(update_team, delete_team))
        .routes(routes!(put_team_members))
        .routes(routes!(list_schedules, create_schedule))
        .routes(routes!(get_schedule, update_schedule, delete_schedule))
        .routes(routes!(create_rotation))
        .routes(routes!(update_rotation, delete_rotation))
        .routes(routes!(create_override))
        .routes(routes!(delete_override))
        .routes(routes!(schedule_timeline))
        .routes(routes!(who_is_on_call))
        .routes(routes!(list_escalations, create_escalation))
        .routes(routes!(put_escalation, delete_escalation))
        .routes(routes!(list_integrations, create_integration))
        .routes(routes!(update_integration, delete_integration))
        .routes(routes!(rotate_integration_key))
}

fn bad(m: impl Into<String>) -> ApiError {
    ApiError::BadRequest(m.into())
}

async fn same_workspace(
    s: &AppState,
    table: &'static str,
    id: Uuid,
    workspace_id: Uuid,
) -> ApiResult<()> {
    let sql = format!("SELECT 1 FROM {table} WHERE id = $1 AND workspace_id = $2");
    let ok: Option<(i32,)> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(workspace_id)
        .fetch_optional(&s.db)
        .await?;
    ok.map(|_| ()).ok_or_else(|| {
        bad(format!(
            "{} not found in this workspace",
            table.trim_start_matches("ops_").trim_end_matches('s')
        ))
    })
}

// ---- teams ------------------------------------------------------------------------------------

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct TeamOut {
    pub id: Uuid,
    pub name: String,
    pub member_ids: Vec<Uuid>,
}

const TEAM_SELECT: &str = "SELECT t.id, t.name, COALESCE((SELECT array_agg(m.user_id) FROM ops_team_members m WHERE m.team_id = t.id), '{}') AS member_ids FROM ops_teams t";

#[utoipa::path(get, operation_id = "listOpsTeams", path = "/workspaces/{id}/ops/teams", tag = "operations",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<TeamOut>), (status = 404)), security(("bearer" = [])))]
async fn list_teams(
    State(s): State<AppState>,
    user: AuthUser,
    Path(ws): Path<Uuid>,
) -> ApiResult<Json<Vec<TeamOut>>> {
    ops_access(&s, user.id, ws, Role::Viewer).await?;
    let sql = format!("{TEAM_SELECT} WHERE t.workspace_id = $1 ORDER BY t.name");
    Ok(Json(
        sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(ws)
            .fetch_all(&s.db)
            .await?,
    ))
}

#[derive(Deserialize, ToSchema)]
pub struct OpsNameBody {
    pub name: String,
}

async fn team_out(s: &AppState, id: Uuid) -> ApiResult<TeamOut> {
    let sql = format!("{TEAM_SELECT} WHERE t.id = $1");
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_one(&s.db)
        .await?)
}

#[utoipa::path(post, operation_id = "createOpsTeam", path = "/workspaces/{id}/ops/teams", tag = "operations",
    params(("id" = Uuid, Path)), request_body = OpsNameBody, responses((status = 200, body = TeamOut), (status = 403)), security(("bearer" = [])))]
async fn create_team(
    State(s): State<AppState>,
    user: AuthUser,
    Path(ws): Path<Uuid>,
    Json(b): Json<OpsNameBody>,
) -> ApiResult<Json<TeamOut>> {
    ops_access(&s, user.id, ws, Role::Admin).await?;
    short(&b.name, 100, "name")?;
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO ops_teams (id, workspace_id, name) VALUES ($1,$2,$3)")
        .bind(id)
        .bind(ws)
        .bind(b.name.trim())
        .execute(&s.db)
        .await?;
    Ok(Json(team_out(&s, id).await?))
}

#[utoipa::path(patch, operation_id = "updateOpsTeam", path = "/ops/teams/{id}", tag = "operations",
    params(("id" = Uuid, Path)), request_body = OpsNameBody, responses((status = 200, body = TeamOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn update_team(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<OpsNameBody>,
) -> ApiResult<Json<TeamOut>> {
    ops_scoped(&s, user.id, "ops_teams", id, Role::Admin).await?;
    short(&b.name, 100, "name")?;
    sqlx::query("UPDATE ops_teams SET name = $2 WHERE id = $1")
        .bind(id)
        .bind(b.name.trim())
        .execute(&s.db)
        .await?;
    Ok(Json(team_out(&s, id).await?))
}

#[utoipa::path(delete, operation_id = "deleteOpsTeam", path = "/ops/teams/{id}", tag = "operations",
    params(("id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn delete_team(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    ops_scoped(&s, user.id, "ops_teams", id, Role::Admin).await?;
    sqlx::query("DELETE FROM ops_teams WHERE id = $1")
        .bind(id)
        .execute(&s.db)
        .await?;
    // Escalation steps that named the team have nobody left to tell.
    sqlx::query("DELETE FROM ops_escalation_steps WHERE target_type = 'team' AND target_id = $1")
        .bind(id)
        .execute(&s.db)
        .await?;
    Ok(Json(OkOut { ok: true }))
}

#[derive(Deserialize, ToSchema)]
pub struct MembersBody {
    pub user_ids: Vec<Uuid>,
}

#[utoipa::path(put, operation_id = "putOpsTeamMembers", path = "/ops/teams/{id}/members", tag = "operations",
    params(("id" = Uuid, Path)), request_body = MembersBody, responses((status = 200, body = TeamOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn put_team_members(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<MembersBody>,
) -> ApiResult<Json<TeamOut>> {
    let ws = ops_scoped(&s, user.id, "ops_teams", id, Role::Admin).await?;
    if b.user_ids.len() > 200 {
        return Err(bad("a team has at most 200 members"));
    }
    check_people(&s, ws, &b.user_ids).await?;
    let mut tx = s.db.begin().await?;
    sqlx::query("DELETE FROM ops_team_members WHERE team_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO ops_team_members (team_id, user_id) SELECT $1, u FROM unnest($2::uuid[]) u ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(&b.user_ids)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(team_out(&s, id).await?))
}

// ---- schedules --------------------------------------------------------------------------------

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct RotationOut {
    pub id: Uuid,
    pub name: String,
    pub starts_at: DateTime<Utc>,
    pub ends_at: Option<DateTime<Utc>>,
    pub length_minutes: i32,
    pub participants: Vec<Uuid>,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct OverrideOut {
    pub id: Uuid,
    pub user_id: Uuid,
    pub starts_at: DateTime<Utc>,
    pub ends_at: DateTime<Utc>,
}

#[derive(Serialize, ToSchema)]
pub struct ScheduleOut {
    pub id: Uuid,
    pub name: String,
    pub team_id: Option<Uuid>,
    /// Who is on call right now.
    pub on_call: Vec<Uuid>,
    /// When that changes next, within the coming 60 days.
    pub next_handover: Option<DateTime<Utc>>,
    pub rotations: Vec<RotationOut>,
    /// Current and future overrides.
    pub overrides: Vec<OverrideOut>,
}

async fn schedule_out(s: &AppState, id: Uuid) -> ApiResult<ScheduleOut> {
    let (name, team_id): (String, Option<Uuid>) =
        sqlx::query_as("SELECT name, team_id FROM ops_schedules WHERE id = $1")
            .bind(id)
            .fetch_one(&s.db)
            .await?;
    let rotations: Vec<RotationOut> = sqlx::query_as(
        "SELECT id, name, starts_at, ends_at, length_minutes, participants FROM ops_rotations WHERE schedule_id = $1 ORDER BY sort_order, created_at",
    )
    .bind(id)
    .fetch_all(&s.db)
    .await?;
    let overrides: Vec<OverrideOut> = sqlx::query_as(
        "SELECT id, user_id, starts_at, ends_at FROM ops_overrides WHERE schedule_id = $1 AND ends_at > now() ORDER BY starts_at",
    )
    .bind(id)
    .fetch_all(&s.db)
    .await?;
    let (r, o) = schedule_parts(s, id).await?;
    let now = Utc::now();
    let shifts = oncall::timeline(&r, &o, now, now + Duration::days(60));
    Ok(ScheduleOut {
        id,
        name,
        team_id,
        on_call: shifts
            .first()
            .map(|f| f.user_ids.clone())
            .unwrap_or_default(),
        next_handover: shifts.get(1).map(|x| x.starts_at),
        rotations,
        overrides,
    })
}

#[utoipa::path(get, operation_id = "listOpsSchedules", path = "/workspaces/{id}/ops/schedules", tag = "operations",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<ScheduleOut>), (status = 404)), security(("bearer" = [])))]
async fn list_schedules(
    State(s): State<AppState>,
    user: AuthUser,
    Path(ws): Path<Uuid>,
) -> ApiResult<Json<Vec<ScheduleOut>>> {
    ops_access(&s, user.id, ws, Role::Viewer).await?;
    let ids: Vec<(Uuid,)> =
        sqlx::query_as("SELECT id FROM ops_schedules WHERE workspace_id = $1 ORDER BY name")
            .bind(ws)
            .fetch_all(&s.db)
            .await?;
    let mut out = vec![];
    for (id,) in ids {
        out.push(schedule_out(&s, id).await?);
    }
    Ok(Json(out))
}

#[derive(Deserialize, ToSchema)]
pub struct OpsScheduleBody {
    pub name: String,
    pub team_id: Option<Uuid>,
}

#[utoipa::path(post, operation_id = "createOpsSchedule", path = "/workspaces/{id}/ops/schedules", tag = "operations",
    params(("id" = Uuid, Path)), request_body = OpsScheduleBody, responses((status = 200, body = ScheduleOut), (status = 400), (status = 403)), security(("bearer" = [])))]
async fn create_schedule(
    State(s): State<AppState>,
    user: AuthUser,
    Path(ws): Path<Uuid>,
    Json(b): Json<OpsScheduleBody>,
) -> ApiResult<Json<ScheduleOut>> {
    ops_access(&s, user.id, ws, Role::Admin).await?;
    short(&b.name, 100, "name")?;
    if let Some(t) = b.team_id {
        same_workspace(&s, "ops_teams", t, ws).await?;
    }
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO ops_schedules (id, workspace_id, team_id, name) VALUES ($1,$2,$3,$4)")
        .bind(id)
        .bind(ws)
        .bind(b.team_id)
        .bind(b.name.trim())
        .execute(&s.db)
        .await?;
    Ok(Json(schedule_out(&s, id).await?))
}

#[utoipa::path(get, operation_id = "getOpsSchedule", path = "/ops/schedules/{id}", tag = "operations",
    params(("id" = Uuid, Path)), responses((status = 200, body = ScheduleOut), (status = 404)), security(("bearer" = [])))]
async fn get_schedule(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ScheduleOut>> {
    ops_scoped(&s, user.id, "ops_schedules", id, Role::Viewer).await?;
    Ok(Json(schedule_out(&s, id).await?))
}

#[utoipa::path(patch, operation_id = "updateOpsSchedule", path = "/ops/schedules/{id}", tag = "operations",
    params(("id" = Uuid, Path)), request_body = OpsScheduleBody, responses((status = 200, body = ScheduleOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn update_schedule(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<OpsScheduleBody>,
) -> ApiResult<Json<ScheduleOut>> {
    let ws = ops_scoped(&s, user.id, "ops_schedules", id, Role::Admin).await?;
    short(&b.name, 100, "name")?;
    if let Some(t) = b.team_id {
        same_workspace(&s, "ops_teams", t, ws).await?;
    }
    sqlx::query("UPDATE ops_schedules SET name = $2, team_id = $3 WHERE id = $1")
        .bind(id)
        .bind(b.name.trim())
        .bind(b.team_id)
        .execute(&s.db)
        .await?;
    Ok(Json(schedule_out(&s, id).await?))
}

#[utoipa::path(delete, operation_id = "deleteOpsSchedule", path = "/ops/schedules/{id}", tag = "operations",
    params(("id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn delete_schedule(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    ops_scoped(&s, user.id, "ops_schedules", id, Role::Admin).await?;
    sqlx::query("DELETE FROM ops_schedules WHERE id = $1")
        .bind(id)
        .execute(&s.db)
        .await?;
    sqlx::query(
        "DELETE FROM ops_escalation_steps WHERE target_type = 'schedule' AND target_id = $1",
    )
    .bind(id)
    .execute(&s.db)
    .await?;
    Ok(Json(OkOut { ok: true }))
}

#[derive(Deserialize, ToSchema)]
pub struct RotationBody {
    pub name: String,
    pub starts_at: DateTime<Utc>,
    pub ends_at: Option<DateTime<Utc>>,
    /// Length of one turn: 1440 is daily, 10080 weekly. At least 60.
    pub length_minutes: i32,
    /// In the order they take turns.
    pub participants: Vec<Uuid>,
}

async fn check_rotation(s: &AppState, ws: Uuid, b: &RotationBody) -> ApiResult<()> {
    short(&b.name, 100, "name")?;
    if !(60..=525_600).contains(&b.length_minutes) {
        return Err(bad("a turn lasts between one hour and a year"));
    }
    if b.ends_at.is_some_and(|e| e <= b.starts_at) {
        return Err(bad("the rotation must end after it starts"));
    }
    if b.participants.len() > 100 {
        return Err(bad("a rotation has at most 100 participants"));
    }
    check_people(s, ws, &b.participants).await
}

async fn rotation_schedule(
    s: &AppState,
    user: &AuthUser,
    rotation: Uuid,
) -> ApiResult<(Uuid, Uuid)> {
    let row: Option<(Uuid,)> =
        sqlx::query_as("SELECT schedule_id FROM ops_rotations WHERE id = $1")
            .bind(rotation)
            .fetch_optional(&s.db)
            .await?;
    let (schedule,) = row.ok_or(ApiError::NotFound)?;
    let ws = ops_scoped(s, user.id, "ops_schedules", schedule, Role::Admin).await?;
    Ok((schedule, ws))
}

#[utoipa::path(post, operation_id = "createOpsRotation", path = "/ops/schedules/{id}/rotations", tag = "operations",
    params(("id" = Uuid, Path)), request_body = RotationBody, responses((status = 200, body = ScheduleOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn create_rotation(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<RotationBody>,
) -> ApiResult<Json<ScheduleOut>> {
    let ws = ops_scoped(&s, user.id, "ops_schedules", id, Role::Admin).await?;
    check_rotation(&s, ws, &b).await?;
    let (n,): (i64,) = sqlx::query_as("SELECT count(*) FROM ops_rotations WHERE schedule_id = $1")
        .bind(id)
        .fetch_one(&s.db)
        .await?;
    if n >= 20 {
        return Err(bad("a schedule has at most 20 rotations"));
    }
    sqlx::query(
        "INSERT INTO ops_rotations (id, schedule_id, name, starts_at, ends_at, length_minutes, participants, sort_order)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(Uuid::new_v4())
    .bind(id)
    .bind(b.name.trim())
    .bind(b.starts_at)
    .bind(b.ends_at)
    .bind(b.length_minutes)
    .bind(&b.participants)
    .bind(n as i32)
    .execute(&s.db)
    .await?;
    Ok(Json(schedule_out(&s, id).await?))
}

#[utoipa::path(put, operation_id = "updateOpsRotation", path = "/ops/rotations/{id}", tag = "operations",
    params(("id" = Uuid, Path)), request_body = RotationBody, responses((status = 200, body = ScheduleOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn update_rotation(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<RotationBody>,
) -> ApiResult<Json<ScheduleOut>> {
    let (schedule, ws) = rotation_schedule(&s, &user, id).await?;
    check_rotation(&s, ws, &b).await?;
    sqlx::query(
        "UPDATE ops_rotations SET name = $2, starts_at = $3, ends_at = $4, length_minutes = $5, participants = $6 WHERE id = $1",
    )
    .bind(id)
    .bind(b.name.trim())
    .bind(b.starts_at)
    .bind(b.ends_at)
    .bind(b.length_minutes)
    .bind(&b.participants)
    .execute(&s.db)
    .await?;
    Ok(Json(schedule_out(&s, schedule).await?))
}

#[utoipa::path(delete, operation_id = "deleteOpsRotation", path = "/ops/rotations/{id}", tag = "operations",
    params(("id" = Uuid, Path)), responses((status = 200, body = ScheduleOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn delete_rotation(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ScheduleOut>> {
    let (schedule, _) = rotation_schedule(&s, &user, id).await?;
    sqlx::query("DELETE FROM ops_rotations WHERE id = $1")
        .bind(id)
        .execute(&s.db)
        .await?;
    Ok(Json(schedule_out(&s, schedule).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct OverrideBody {
    pub user_id: Uuid,
    pub starts_at: DateTime<Utc>,
    pub ends_at: DateTime<Utc>,
}

/// Somebody takes over for a while. Members may do it (swapping a shift needs no admin), as in
/// Opsgenie.
#[utoipa::path(post, operation_id = "createOpsOverride", path = "/ops/schedules/{id}/overrides", tag = "operations",
    params(("id" = Uuid, Path)), request_body = OverrideBody, responses((status = 200, body = ScheduleOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn create_override(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<OverrideBody>,
) -> ApiResult<Json<ScheduleOut>> {
    let ws = ops_scoped(&s, user.id, "ops_schedules", id, Role::Member).await?;
    if b.ends_at <= b.starts_at {
        return Err(bad("the override must end after it starts"));
    }
    if b.ends_at - b.starts_at > Duration::days(90) {
        return Err(bad("an override lasts at most 90 days"));
    }
    check_people(&s, ws, &[b.user_id]).await?;
    sqlx::query(
        "INSERT INTO ops_overrides (id, schedule_id, user_id, starts_at, ends_at, created_by) VALUES ($1,$2,$3,$4,$5,$6)",
    )
    .bind(Uuid::new_v4())
    .bind(id)
    .bind(b.user_id)
    .bind(b.starts_at)
    .bind(b.ends_at)
    .bind(user.id)
    .execute(&s.db)
    .await?;
    Ok(Json(schedule_out(&s, id).await?))
}

#[utoipa::path(delete, operation_id = "deleteOpsOverride", path = "/ops/overrides/{id}", tag = "operations",
    params(("id" = Uuid, Path)), responses((status = 200, body = ScheduleOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn delete_override(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ScheduleOut>> {
    let row: Option<(Uuid,)> =
        sqlx::query_as("SELECT schedule_id FROM ops_overrides WHERE id = $1")
            .bind(id)
            .fetch_optional(&s.db)
            .await?;
    let (schedule,) = row.ok_or(ApiError::NotFound)?;
    ops_scoped(&s, user.id, "ops_schedules", schedule, Role::Member).await?;
    sqlx::query("DELETE FROM ops_overrides WHERE id = $1")
        .bind(id)
        .execute(&s.db)
        .await?;
    Ok(Json(schedule_out(&s, schedule).await?))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct RangeQuery {
    pub from: DateTime<Utc>,
    pub to: DateTime<Utc>,
}

/// Who is on call over a range of at most 62 days, as consecutive shifts.
#[utoipa::path(get, operation_id = "getOpsScheduleTimeline", path = "/ops/schedules/{id}/timeline", tag = "operations",
    params(("id" = Uuid, Path), RangeQuery), responses((status = 200, body = Vec<oncall::Shift>), (status = 400), (status = 404)), security(("bearer" = [])))]
async fn schedule_timeline(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Query(q): Query<RangeQuery>,
) -> ApiResult<Json<Vec<oncall::Shift>>> {
    ops_scoped(&s, user.id, "ops_schedules", id, Role::Viewer).await?;
    if q.to <= q.from || q.to - q.from > Duration::days(62) {
        return Err(bad("the range must be positive and at most 62 days"));
    }
    let (r, o) = schedule_parts(&s, id).await?;
    Ok(Json(oncall::timeline(&r, &o, q.from, q.to)))
}

#[derive(Serialize, ToSchema)]
pub struct OnCallOut {
    pub schedule_id: Uuid,
    pub schedule_name: String,
    pub user_ids: Vec<Uuid>,
}

/// Who is on call right now, schedule by schedule.
#[utoipa::path(get, operation_id = "whoIsOnCall", path = "/workspaces/{id}/ops/on-call", tag = "operations",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<OnCallOut>), (status = 404)), security(("bearer" = [])))]
pub(super) async fn who_is_on_call(
    State(s): State<AppState>,
    user: AuthUser,
    Path(ws): Path<Uuid>,
) -> ApiResult<Json<Vec<OnCallOut>>> {
    ops_access(&s, user.id, ws, Role::Viewer).await?;
    let rows: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id, name FROM ops_schedules WHERE workspace_id = $1 ORDER BY name")
            .bind(ws)
            .fetch_all(&s.db)
            .await?;
    let mut out = vec![];
    for (id, name) in rows {
        out.push(OnCallOut {
            schedule_id: id,
            schedule_name: name,
            user_ids: crate::services::ops::on_call_now(&s, id).await?,
        });
    }
    Ok(Json(out))
}

// ---- escalations ------------------------------------------------------------------------------

#[derive(Serialize, Deserialize, ToSchema, sqlx::FromRow, Clone)]
pub struct StepBody {
    /// Minutes after the alert (or the start of a repeat) before this step runs.
    pub delay_minutes: i32,
    /// `user`, `schedule` (whoever is on call) or `team` (all its members).
    pub target_type: String,
    pub target_id: Uuid,
}

#[derive(Serialize, ToSchema)]
pub struct EscalationOut {
    pub id: Uuid,
    pub name: String,
    pub repeat_after_minutes: Option<i32>,
    pub repeat_count: i32,
    pub steps: Vec<StepBody>,
}

async fn escalation_out(s: &AppState, id: Uuid) -> ApiResult<EscalationOut> {
    let (name, repeat_after_minutes, repeat_count): (String, Option<i32>, i32) = sqlx::query_as(
        "SELECT name, repeat_after_minutes, repeat_count FROM ops_escalations WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&s.db)
    .await?;
    let steps = sqlx::query_as(
        "SELECT delay_minutes, target_type, target_id FROM ops_escalation_steps WHERE escalation_id = $1 ORDER BY sort_order",
    )
    .bind(id)
    .fetch_all(&s.db)
    .await?;
    Ok(EscalationOut {
        id,
        name,
        repeat_after_minutes,
        repeat_count,
        steps,
    })
}

#[utoipa::path(get, operation_id = "listOpsEscalations", path = "/workspaces/{id}/ops/escalations", tag = "operations",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<EscalationOut>), (status = 404)), security(("bearer" = [])))]
async fn list_escalations(
    State(s): State<AppState>,
    user: AuthUser,
    Path(ws): Path<Uuid>,
) -> ApiResult<Json<Vec<EscalationOut>>> {
    ops_access(&s, user.id, ws, Role::Viewer).await?;
    let ids: Vec<(Uuid,)> =
        sqlx::query_as("SELECT id FROM ops_escalations WHERE workspace_id = $1 ORDER BY name")
            .bind(ws)
            .fetch_all(&s.db)
            .await?;
    let mut out = vec![];
    for (id,) in ids {
        out.push(escalation_out(&s, id).await?);
    }
    Ok(Json(out))
}

#[derive(Deserialize, ToSchema)]
pub struct EscalationBody {
    pub name: String,
    /// Run the steps again after this many minutes, `repeat_count` times, while nobody answers.
    pub repeat_after_minutes: Option<i32>,
    pub repeat_count: Option<i32>,
    pub steps: Vec<StepBody>,
}

async fn check_escalation(s: &AppState, ws: Uuid, b: &EscalationBody) -> ApiResult<()> {
    short(&b.name, 100, "name")?;
    if b.steps.is_empty() || b.steps.len() > 20 {
        return Err(bad("an escalation has 1 to 20 steps"));
    }
    if b.repeat_after_minutes
        .is_some_and(|m| !(1..=1440).contains(&m))
        || b.repeat_count.is_some_and(|c| !(0..=20).contains(&c))
    {
        return Err(bad("repeat after 1 to 1440 minutes, at most 20 times"));
    }
    let mut last = 0;
    for st in &b.steps {
        if !(0..=1440).contains(&st.delay_minutes) {
            return Err(bad("a step waits 0 to 1440 minutes"));
        }
        if st.delay_minutes < last {
            return Err(bad("steps must be in the order of their delays"));
        }
        last = st.delay_minutes;
        match st.target_type.as_str() {
            "user" => check_people(s, ws, &[st.target_id]).await?,
            "schedule" => same_workspace(s, "ops_schedules", st.target_id, ws).await?,
            "team" => same_workspace(s, "ops_teams", st.target_id, ws).await?,
            _ => return Err(bad("target_type must be user, schedule or team")),
        }
    }
    Ok(())
}

async fn write_steps(
    tx: &mut sqlx::PgConnection,
    id: Uuid,
    steps: &[StepBody],
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM ops_escalation_steps WHERE escalation_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    for (i, st) in steps.iter().enumerate() {
        sqlx::query(
            "INSERT INTO ops_escalation_steps (id, escalation_id, sort_order, delay_minutes, target_type, target_id) VALUES ($1,$2,$3,$4,$5,$6)",
        )
        .bind(Uuid::new_v4())
        .bind(id)
        .bind(i as i32)
        .bind(st.delay_minutes)
        .bind(&st.target_type)
        .bind(st.target_id)
        .execute(&mut *tx)
        .await?;
    }
    Ok(())
}

#[utoipa::path(post, operation_id = "createOpsEscalation", path = "/workspaces/{id}/ops/escalations", tag = "operations",
    params(("id" = Uuid, Path)), request_body = EscalationBody, responses((status = 200, body = EscalationOut), (status = 400), (status = 403)), security(("bearer" = [])))]
async fn create_escalation(
    State(s): State<AppState>,
    user: AuthUser,
    Path(ws): Path<Uuid>,
    Json(b): Json<EscalationBody>,
) -> ApiResult<Json<EscalationOut>> {
    ops_access(&s, user.id, ws, Role::Admin).await?;
    check_escalation(&s, ws, &b).await?;
    let id = Uuid::new_v4();
    let mut tx = s.db.begin().await?;
    sqlx::query(
        "INSERT INTO ops_escalations (id, workspace_id, name, repeat_after_minutes, repeat_count) VALUES ($1,$2,$3,$4,$5)",
    )
    .bind(id)
    .bind(ws)
    .bind(b.name.trim())
    .bind(b.repeat_after_minutes)
    .bind(b.repeat_count.unwrap_or(0))
    .execute(&mut *tx)
    .await?;
    write_steps(&mut tx, id, &b.steps).await?;
    tx.commit().await?;
    Ok(Json(escalation_out(&s, id).await?))
}

#[utoipa::path(put, operation_id = "putOpsEscalation", path = "/ops/escalations/{id}", tag = "operations",
    params(("id" = Uuid, Path)), request_body = EscalationBody, responses((status = 200, body = EscalationOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn put_escalation(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<EscalationBody>,
) -> ApiResult<Json<EscalationOut>> {
    let ws = ops_scoped(&s, user.id, "ops_escalations", id, Role::Admin).await?;
    check_escalation(&s, ws, &b).await?;
    let mut tx = s.db.begin().await?;
    sqlx::query(
        "UPDATE ops_escalations SET name = $2, repeat_after_minutes = $3, repeat_count = $4 WHERE id = $1",
    )
    .bind(id)
    .bind(b.name.trim())
    .bind(b.repeat_after_minutes)
    .bind(b.repeat_count.unwrap_or(0))
    .execute(&mut *tx)
    .await?;
    write_steps(&mut tx, id, &b.steps).await?;
    tx.commit().await?;
    Ok(Json(escalation_out(&s, id).await?))
}

#[utoipa::path(delete, operation_id = "deleteOpsEscalation", path = "/ops/escalations/{id}", tag = "operations",
    params(("id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn delete_escalation(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    ops_scoped(&s, user.id, "ops_escalations", id, Role::Admin).await?;
    sqlx::query("DELETE FROM ops_escalations WHERE id = $1")
        .bind(id)
        .execute(&s.db)
        .await?;
    Ok(Json(OkOut { ok: true }))
}

// ---- integrations -----------------------------------------------------------------------------

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct OpsIntegrationOut {
    pub id: Uuid,
    pub name: String,
    /// The start of the API key, to recognise it.
    pub token_prefix: String,
    pub email_local: Option<String>,
    pub team_id: Option<Uuid>,
    pub escalation_id: Option<Uuid>,
    pub default_priority: String,
    pub enabled: bool,
    pub last_used_at: Option<DateTime<Utc>>,
    /// The address alerts can be mailed to, when the instance has a service desk mail domain.
    #[sqlx(skip)]
    pub email_address: Option<String>,
    /// The API key; only in the answer that created or renewed it.
    #[sqlx(skip)]
    pub api_key: Option<String>,
}

const INTEGRATION_COLS: &str = "id, name, token_prefix, email_local, team_id, escalation_id, default_priority, enabled, last_used_at";

fn with_address(s: &AppState, mut i: OpsIntegrationOut) -> OpsIntegrationOut {
    i.email_address = s
        .config
        .service_desk_mail
        .as_ref()
        .zip(i.email_local.as_ref())
        .map(|(c, l)| c.address(l));
    i
}

async fn integration_out(s: &AppState, id: Uuid) -> ApiResult<OpsIntegrationOut> {
    let sql = format!("SELECT {INTEGRATION_COLS} FROM ops_integrations WHERE id = $1");
    let i = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_one(&s.db)
        .await?;
    Ok(with_address(s, i))
}

fn new_key() -> (String, Vec<u8>, String) {
    let key = format!("ops_{}", random_token());
    let prefix: String = key.chars().take(10).collect();
    (key.clone(), hash_token(&key), prefix)
}

#[utoipa::path(get, operation_id = "listOpsIntegrations", path = "/workspaces/{id}/ops/integrations", tag = "operations",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<OpsIntegrationOut>), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn list_integrations(
    State(s): State<AppState>,
    user: AuthUser,
    Path(ws): Path<Uuid>,
) -> ApiResult<Json<Vec<OpsIntegrationOut>>> {
    ops_access(&s, user.id, ws, Role::Admin).await?;
    let sql = format!(
        "SELECT {INTEGRATION_COLS} FROM ops_integrations WHERE workspace_id = $1 ORDER BY name"
    );
    let rows: Vec<OpsIntegrationOut> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(ws)
        .fetch_all(&s.db)
        .await?;
    Ok(Json(
        rows.into_iter().map(|i| with_address(&s, i)).collect(),
    ))
}

#[derive(Deserialize, ToSchema)]
pub struct IntegrationBody {
    pub name: String,
    pub team_id: Option<Uuid>,
    pub escalation_id: Option<Uuid>,
    /// `P1`..`P5`, for alerts that bring none. Default `P3`.
    pub default_priority: Option<String>,
    /// Local part of an address on the service desk mail domain; empty: none.
    pub email_local: Option<String>,
    pub enabled: Option<bool>,
}

async fn check_integration(
    s: &AppState,
    ws: Uuid,
    b: &IntegrationBody,
) -> ApiResult<Option<String>> {
    short(&b.name, 100, "name")?;
    if let Some(t) = b.team_id {
        same_workspace(s, "ops_teams", t, ws).await?;
    }
    if let Some(e) = b.escalation_id {
        same_workspace(s, "ops_escalations", e, ws).await?;
    }
    if b.default_priority
        .as_deref()
        .is_some_and(|p| !valid_priority(p))
    {
        return Err(bad("priority must be P1 to P5"));
    }
    let local = b
        .email_local
        .as_deref()
        .map(|l| l.trim().to_ascii_lowercase())
        .filter(|l| !l.is_empty());
    if let Some(l) = &local {
        if s.config.service_desk_mail.is_none() {
            return Err(bad("this instance has no mail domain for incoming mail"));
        }
        if !crate::services::service_desk::valid_local(l) {
            return Err(bad(
                "the address may contain letters, digits, '.', '_' and '-'",
            ));
        }
        // One address, one meaning: not also a service desk's.
        let (desk,): (bool,) =
            sqlx::query_as("SELECT EXISTS (SELECT 1 FROM service_desks WHERE email_local = $1)")
                .bind(l)
                .fetch_one(&s.db)
                .await?;
        if desk {
            return Err(ApiError::Conflict);
        }
    }
    Ok(local)
}

#[utoipa::path(post, operation_id = "createOpsIntegration", path = "/workspaces/{id}/ops/integrations", tag = "operations",
    params(("id" = Uuid, Path)), request_body = IntegrationBody, responses((status = 200, body = OpsIntegrationOut), (status = 400), (status = 403), (status = 409)), security(("bearer" = [])))]
async fn create_integration(
    State(s): State<AppState>,
    user: AuthUser,
    Path(ws): Path<Uuid>,
    Json(b): Json<IntegrationBody>,
) -> ApiResult<Json<OpsIntegrationOut>> {
    ops_access(&s, user.id, ws, Role::Admin).await?;
    let local = check_integration(&s, ws, &b).await?;
    let (key, hash, prefix) = new_key();
    let id = Uuid::new_v4();
    let res = sqlx::query(
        "INSERT INTO ops_integrations (id, workspace_id, name, token_hash, token_prefix, email_local, team_id, escalation_id, default_priority, enabled)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
    )
    .bind(id)
    .bind(ws)
    .bind(b.name.trim())
    .bind(hash)
    .bind(prefix)
    .bind(local)
    .bind(b.team_id)
    .bind(b.escalation_id)
    .bind(b.default_priority.as_deref().unwrap_or("P3"))
    .bind(b.enabled.unwrap_or(true))
    .execute(&s.db)
    .await;
    match res {
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => return Err(ApiError::Conflict),
        r => r?,
    };
    let mut out = integration_out(&s, id).await?;
    out.api_key = Some(key);
    Ok(Json(out))
}

#[utoipa::path(put, operation_id = "updateOpsIntegration", path = "/ops/integrations/{id}", tag = "operations",
    params(("id" = Uuid, Path)), request_body = IntegrationBody, responses((status = 200, body = OpsIntegrationOut), (status = 400), (status = 403), (status = 404), (status = 409)), security(("bearer" = [])))]
async fn update_integration(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<IntegrationBody>,
) -> ApiResult<Json<OpsIntegrationOut>> {
    let ws = ops_scoped(&s, user.id, "ops_integrations", id, Role::Admin).await?;
    let local = check_integration(&s, ws, &b).await?;
    let res = sqlx::query(
        "UPDATE ops_integrations SET name = $2, email_local = $3, team_id = $4, escalation_id = $5,
                default_priority = COALESCE($6, default_priority), enabled = COALESCE($7, enabled) WHERE id = $1",
    )
    .bind(id)
    .bind(b.name.trim())
    .bind(local)
    .bind(b.team_id)
    .bind(b.escalation_id)
    .bind(&b.default_priority)
    .bind(b.enabled)
    .execute(&s.db)
    .await;
    match res {
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => return Err(ApiError::Conflict),
        r => r?,
    };
    Ok(Json(integration_out(&s, id).await?))
}

#[utoipa::path(delete, operation_id = "deleteOpsIntegration", path = "/ops/integrations/{id}", tag = "operations",
    params(("id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn delete_integration(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    ops_scoped(&s, user.id, "ops_integrations", id, Role::Admin).await?;
    sqlx::query("DELETE FROM ops_integrations WHERE id = $1")
        .bind(id)
        .execute(&s.db)
        .await?;
    Ok(Json(OkOut { ok: true }))
}

/// A new API key; the old one stops working at once.
#[utoipa::path(post, operation_id = "rotateOpsIntegrationKey", path = "/ops/integrations/{id}/key", tag = "operations",
    params(("id" = Uuid, Path)), responses((status = 200, body = OpsIntegrationOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn rotate_integration_key(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OpsIntegrationOut>> {
    ops_scoped(&s, user.id, "ops_integrations", id, Role::Admin).await?;
    let (key, hash, prefix) = new_key();
    sqlx::query("UPDATE ops_integrations SET token_hash = $2, token_prefix = $3 WHERE id = $1")
        .bind(id)
        .bind(hash)
        .bind(prefix)
        .execute(&s.db)
        .await?;
    let mut out = integration_out(&s, id).await?;
    out.api_key = Some(key);
    Ok(Json(out))
}
