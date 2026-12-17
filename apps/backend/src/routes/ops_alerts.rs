//! Alerts and incidents of a workspace: the lists, the actions people take on them (acknowledge,
//! close, snooze, notes, owner, priority), incidents with their timeline, stakeholders, linked
//! issue and post-incident review, and the live stream that keeps the lists current.

use axum::{
    extract::{Path, Query, State},
    Json,
};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sqlx::types::Json as SqlJson;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use crate::{
    domain::rich,
    error::{ApiError, ApiResult},
    security::{
        auth::AuthUser,
        authz::{require_card_role, Role},
    },
    services::ops::{
        self, check_people, incident_url, ops_access, ops_room, ops_scoped, page, valid_priority,
        NewAlert,
    },
    state::AppState,
    util::{clamp_page, short},
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_alerts, create_alert))
        .routes(routes!(alert_by_number))
        .routes(routes!(get_alert, update_alert))
        .routes(routes!(acknowledge_alert))
        .routes(routes!(unacknowledge_alert))
        .routes(routes!(close_alert))
        .routes(routes!(snooze_alert))
        .routes(routes!(note_alert))
        .routes(routes!(alert_incident))
        .routes(routes!(list_incidents, create_incident))
        .routes(routes!(incident_by_number))
        .routes(routes!(get_incident, update_incident))
        .routes(routes!(post_incident_update))
        .routes(routes!(put_stakeholders))
        .routes(routes!(link_alert))
        .routes(routes!(create_postmortem))
        .routes(routes!(ops_events))
}

fn bad(m: impl Into<String>) -> ApiError {
    ApiError::BadRequest(m.into())
}

// ---- alerts -----------------------------------------------------------------------------------

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct AlertOut {
    pub id: Uuid,
    pub workspace_id: Uuid,
    /// The alert's number in the workspace (`#12`).
    pub number: i32,
    pub message: String,
    pub description: String,
    pub alias: String,
    pub priority: String,
    /// `open` or `closed`
    pub status: String,
    pub source: String,
    pub entity: String,
    pub tags: Vec<String>,
    #[schema(value_type = Object)]
    pub details: SqlJson<Value>,
    /// How often it was raised (repeats of the same alias count up).
    pub occurrences: i32,
    pub integration_id: Option<Uuid>,
    pub team_id: Option<Uuid>,
    pub escalation_id: Option<Uuid>,
    pub owner_id: Option<Uuid>,
    pub incident_id: Option<Uuid>,
    pub acknowledged_at: Option<DateTime<Utc>>,
    pub acknowledged_by: Option<Uuid>,
    pub snoozed_until: Option<DateTime<Utc>>,
    pub closed_at: Option<DateTime<Utc>>,
    pub closed_by: Option<Uuid>,
    /// When the next escalation step runs, if one is due.
    pub next_escalation_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub last_occurred_at: DateTime<Utc>,
}

const ALERT_COLS: &str = "id, workspace_id, number, message, description, alias, priority, status, source, entity, tags, details, occurrences,
    integration_id, team_id, escalation_id, owner_id, incident_id, acknowledged_at, acknowledged_by, snoozed_until, closed_at, closed_by,
    next_escalation_at, created_at, updated_at, last_occurred_at";

async fn alert_out(s: &AppState, id: Uuid) -> ApiResult<AlertOut> {
    let sql = format!("SELECT {ALERT_COLS} FROM ops_alerts WHERE id = $1");
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_one(&s.db)
        .await?)
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct AlertQuery {
    /// `open` (default), `unacknowledged`, `closed` or `all`
    pub status: Option<String>,
    /// Comma-separated priorities, e.g. `P1,P2`.
    pub priority: Option<String>,
    /// Text in the message, alias, source or entity.
    pub q: Option<String>,
    pub team: Option<Uuid>,
    pub page: Option<i64>,
    pub limit: Option<i64>,
}

#[derive(Serialize, ToSchema)]
pub struct AlertPage {
    pub total: i64,
    pub alerts: Vec<AlertOut>,
}

#[utoipa::path(get, operation_id = "listOpsAlerts", path = "/workspaces/{id}/ops/alerts", tag = "operations",
    params(("id" = Uuid, Path), AlertQuery), responses((status = 200, body = AlertPage), (status = 400), (status = 404)), security(("bearer" = [])))]
pub(super) async fn list_alerts(
    State(s): State<AppState>,
    user: AuthUser,
    Path(ws): Path<Uuid>,
    Query(q): Query<AlertQuery>,
) -> ApiResult<Json<AlertPage>> {
    ops_access(&s, user.id, ws, Role::Viewer).await?;
    let (page, limit) = clamp_page(q.page, q.limit)?;
    let status = match q.status.as_deref().unwrap_or("open") {
        "open" => "a.status = 'open'",
        "unacknowledged" => "a.status = 'open' AND a.acknowledged_at IS NULL",
        "closed" => "a.status = 'closed'",
        "all" => "true",
        _ => return Err(bad("status must be open, unacknowledged, closed or all")),
    };
    let priorities: Vec<String> = q
        .priority
        .as_deref()
        .map(|p| {
            p.split(',')
                .map(|x| x.trim().to_uppercase())
                .filter(|x| !x.is_empty())
                .collect()
        })
        .unwrap_or_default();
    if priorities.iter().any(|p| !valid_priority(p)) {
        return Err(bad("priority must be P1 to P5"));
    }
    let pattern =
        q.q.as_deref()
            .map(str::trim)
            .filter(|k| !k.is_empty())
            .map(|k| {
                format!(
                    "%{}%",
                    k.chars()
                        .take(200)
                        .collect::<String>()
                        .replace('\\', "\\\\")
                        .replace('%', "\\%")
                        .replace('_', "\\_")
                )
            });
    let filter = format!(
        "a.workspace_id = $1 AND {status} AND (cardinality($2::text[]) = 0 OR a.priority = ANY($2))
           AND ($3::text IS NULL OR a.message ILIKE $3 OR a.alias ILIKE $3 OR a.source ILIKE $3 OR a.entity ILIKE $3)
           AND ($4::uuid IS NULL OR a.team_id = $4)"
    );
    let count = format!("SELECT count(*) FROM ops_alerts a WHERE {filter}");
    let (total,): (i64,) = sqlx::query_as(sqlx::AssertSqlSafe(count))
        .bind(ws)
        .bind(&priorities)
        .bind(&pattern)
        .bind(q.team)
        .fetch_one(&s.db)
        .await?;
    let list = format!(
        "SELECT {ALERT_COLS} FROM ops_alerts a WHERE {filter}
          ORDER BY (a.status = 'open') DESC, a.priority, a.created_at DESC LIMIT $5 OFFSET $6"
    );
    let alerts = sqlx::query_as(sqlx::AssertSqlSafe(list))
        .bind(ws)
        .bind(&priorities)
        .bind(&pattern)
        .bind(q.team)
        .bind(limit)
        .bind((page - 1) * limit)
        .fetch_all(&s.db)
        .await?;
    Ok(Json(AlertPage { total, alerts }))
}

#[derive(Deserialize, ToSchema)]
pub struct CreateAlertBody {
    pub message: String,
    pub description: Option<String>,
    pub priority: Option<String>,
    pub alias: Option<String>,
    pub team_id: Option<Uuid>,
    pub escalation_id: Option<Uuid>,
    pub tags: Option<Vec<String>>,
}

/// An alert raised by hand.
#[utoipa::path(post, operation_id = "createOpsAlert", path = "/workspaces/{id}/ops/alerts", tag = "operations",
    params(("id" = Uuid, Path)), request_body = CreateAlertBody, responses((status = 200, body = AlertOut), (status = 400), (status = 403)), security(("bearer" = [])))]
pub(super) async fn create_alert(
    State(s): State<AppState>,
    user: AuthUser,
    Path(ws): Path<Uuid>,
    Json(b): Json<CreateAlertBody>,
) -> ApiResult<Json<AlertOut>> {
    ops_access(&s, user.id, ws, Role::Member).await?;
    check_refs(&s, ws, b.team_id, b.escalation_id).await?;
    let (id, _) = ops::raise(
        &s,
        NewAlert {
            workspace_id: ws,
            message: b.message,
            alias: b.alias,
            description: b.description.unwrap_or_default(),
            priority: b.priority,
            source: "work".into(),
            entity: String::new(),
            tags: b.tags.unwrap_or_default(),
            details: Map::new(),
            integration_id: None,
            team_id: b.team_id,
            escalation_id: b.escalation_id,
            actor: Some(user.id),
            note: None,
        },
    )
    .await?;
    Ok(Json(alert_out(&s, id).await?))
}

async fn check_refs(
    s: &AppState,
    ws: Uuid,
    team: Option<Uuid>,
    escalation: Option<Uuid>,
) -> ApiResult<()> {
    for (table, id) in [("ops_teams", team), ("ops_escalations", escalation)] {
        if let Some(id) = id {
            let sql = format!("SELECT 1 FROM {table} WHERE id = $1 AND workspace_id = $2");
            let ok: Option<(i32,)> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
                .bind(id)
                .bind(ws)
                .fetch_optional(&s.db)
                .await?;
            if ok.is_none() {
                return Err(bad("team or escalation not found in this workspace"));
            }
        }
    }
    Ok(())
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct AlertLogOut {
    pub id: Uuid,
    pub kind: String,
    pub message: String,
    pub actor_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

#[derive(Serialize, ToSchema)]
pub struct AlertDetail {
    #[serde(flatten)]
    pub alert: AlertOut,
    pub log: Vec<AlertLogOut>,
    /// The incident it belongs to, as `#number`.
    pub incident_number: Option<i32>,
}

async fn alert_detail(s: &AppState, id: Uuid) -> ApiResult<AlertDetail> {
    let alert = alert_out(s, id).await?;
    let log = sqlx::query_as(
        "SELECT id, kind, message, actor_id, created_at FROM ops_alert_log WHERE alert_id = $1 ORDER BY created_at, id LIMIT 1000",
    )
    .bind(id)
    .fetch_all(&s.db)
    .await?;
    let incident_number = match alert.incident_id {
        Some(i) => sqlx::query_as::<_, (i32,)>("SELECT number FROM ops_incidents WHERE id = $1")
            .bind(i)
            .fetch_optional(&s.db)
            .await?
            .map(|r| r.0),
        None => None,
    };
    Ok(AlertDetail {
        alert,
        log,
        incident_number,
    })
}

#[utoipa::path(get, operation_id = "getOpsAlert", path = "/ops/alerts/{id}", tag = "operations",
    params(("id" = Uuid, Path)), responses((status = 200, body = AlertDetail), (status = 404)), security(("bearer" = [])))]
pub(super) async fn get_alert(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<AlertDetail>> {
    ops_scoped(&s, user.id, "ops_alerts", id, Role::Viewer).await?;
    Ok(Json(alert_detail(&s, id).await?))
}

#[utoipa::path(get, operation_id = "getOpsAlertByNumber", path = "/workspaces/{id}/ops/alerts/by-number/{number}", tag = "operations",
    params(("id" = Uuid, Path), ("number" = i32, Path)), responses((status = 200, body = AlertDetail), (status = 404)), security(("bearer" = [])))]
pub(super) async fn alert_by_number(
    State(s): State<AppState>,
    user: AuthUser,
    Path((ws, number)): Path<(Uuid, i32)>,
) -> ApiResult<Json<AlertDetail>> {
    ops_access(&s, user.id, ws, Role::Viewer).await?;
    let row: Option<(Uuid,)> =
        sqlx::query_as("SELECT id FROM ops_alerts WHERE workspace_id = $1 AND number = $2")
            .bind(ws)
            .bind(number)
            .fetch_optional(&s.db)
            .await?;
    let (id,) = row.ok_or(ApiError::NotFound)?;
    Ok(Json(alert_detail(&s, id).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct AlertPatch {
    pub priority: Option<String>,
    /// Who looks after it; `null` with `clear_owner` to remove.
    pub owner_id: Option<Uuid>,
    pub clear_owner: Option<bool>,
}

#[utoipa::path(patch, operation_id = "updateOpsAlert", path = "/ops/alerts/{id}", tag = "operations",
    params(("id" = Uuid, Path)), request_body = AlertPatch, responses((status = 200, body = AlertDetail), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn update_alert(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<AlertPatch>,
) -> ApiResult<Json<AlertDetail>> {
    let ws = ops_scoped(&s, user.id, "ops_alerts", id, Role::Member).await?;
    if let Some(p) = &b.priority {
        if !valid_priority(p) {
            return Err(bad("priority must be P1 to P5"));
        }
        sqlx::query("UPDATE ops_alerts SET priority = $2 WHERE id = $1")
            .bind(id)
            .bind(p)
            .execute(&s.db)
            .await?;
        ops::log(&s, id, "priority", p, Some(user.id)).await?;
    }
    if b.clear_owner == Some(true) {
        sqlx::query("UPDATE ops_alerts SET owner_id = NULL WHERE id = $1")
            .bind(id)
            .execute(&s.db)
            .await?;
        ops::log(&s, id, "assigned", "", Some(user.id)).await?;
    } else if let Some(owner) = b.owner_id {
        check_people(&s, ws, &[owner]).await?;
        sqlx::query("UPDATE ops_alerts SET owner_id = $2 WHERE id = $1")
            .bind(id)
            .bind(owner)
            .execute(&s.db)
            .await?;
        let (name,): (String,) =
            sqlx::query_as("SELECT first_name || ' ' || last_name FROM users WHERE id = $1")
                .bind(owner)
                .fetch_one(&s.db)
                .await?;
        ops::log(&s, id, "assigned", &name, Some(user.id)).await?;
        if owner != user.id {
            let a = alert_out(&s, id).await?;
            let url = ops::alert_url(&s, ws, a.number).await?;
            page(
                &s,
                owner,
                ws,
                "ops_alert",
                ("ops_alert", id),
                &format!(
                    "[{}] Alert #{} was assigned to you: {}",
                    a.priority, a.number, a.message
                ),
                &url,
            )
            .await;
        }
    }
    Ok(Json(alert_detail(&s, id).await?))
}

#[derive(Deserialize, ToSchema, Default)]
pub struct NoteBody {
    pub note: Option<String>,
}

#[utoipa::path(post, operation_id = "acknowledgeOpsAlert", path = "/ops/alerts/{id}/acknowledge", tag = "operations",
    params(("id" = Uuid, Path)), request_body = NoteBody, responses((status = 200, body = AlertDetail), (status = 403), (status = 404)), security(("bearer" = [])))]
pub(super) async fn acknowledge_alert(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<NoteBody>,
) -> ApiResult<Json<AlertDetail>> {
    ops_scoped(&s, user.id, "ops_alerts", id, Role::Member).await?;
    ops::acknowledge(&s, id, Some(user.id), b.note.as_deref().unwrap_or_default()).await?;
    Ok(Json(alert_detail(&s, id).await?))
}

#[utoipa::path(post, operation_id = "unacknowledgeOpsAlert", path = "/ops/alerts/{id}/unacknowledge", tag = "operations",
    params(("id" = Uuid, Path)), responses((status = 200, body = AlertDetail), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn unacknowledge_alert(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<AlertDetail>> {
    ops_scoped(&s, user.id, "ops_alerts", id, Role::Member).await?;
    ops::unacknowledge(&s, id, Some(user.id)).await?;
    Ok(Json(alert_detail(&s, id).await?))
}

#[utoipa::path(post, operation_id = "closeOpsAlert", path = "/ops/alerts/{id}/close", tag = "operations",
    params(("id" = Uuid, Path)), request_body = NoteBody, responses((status = 200, body = AlertDetail), (status = 403), (status = 404)), security(("bearer" = [])))]
pub(super) async fn close_alert(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<NoteBody>,
) -> ApiResult<Json<AlertDetail>> {
    ops_scoped(&s, user.id, "ops_alerts", id, Role::Member).await?;
    ops::close(&s, id, Some(user.id), b.note.as_deref().unwrap_or_default()).await?;
    Ok(Json(alert_detail(&s, id).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct SnoozeBody {
    /// 1 minute to 7 days.
    pub minutes: i64,
}

#[utoipa::path(post, operation_id = "snoozeOpsAlert", path = "/ops/alerts/{id}/snooze", tag = "operations",
    params(("id" = Uuid, Path)), request_body = SnoozeBody, responses((status = 200, body = AlertDetail), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn snooze_alert(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<SnoozeBody>,
) -> ApiResult<Json<AlertDetail>> {
    ops_scoped(&s, user.id, "ops_alerts", id, Role::Member).await?;
    if !(1..=7 * 24 * 60).contains(&b.minutes) {
        return Err(bad("snooze for 1 minute to 7 days"));
    }
    ops::snooze(&s, id, user.id, Utc::now() + Duration::minutes(b.minutes)).await?;
    Ok(Json(alert_detail(&s, id).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct OpsTextBody {
    pub text: String,
}

#[utoipa::path(post, operation_id = "noteOpsAlert", path = "/ops/alerts/{id}/notes", tag = "operations",
    params(("id" = Uuid, Path)), request_body = OpsTextBody, responses((status = 200, body = AlertDetail), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
pub(super) async fn note_alert(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<OpsTextBody>,
) -> ApiResult<Json<AlertDetail>> {
    ops_scoped(&s, user.id, "ops_alerts", id, Role::Member).await?;
    short(&b.text, 5000, "note")?;
    ops::log(&s, id, "note", b.text.trim(), Some(user.id)).await?;
    Ok(Json(alert_detail(&s, id).await?))
}

// ---- incidents --------------------------------------------------------------------------------

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct IncidentOut {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub number: i32,
    pub title: String,
    pub description: String,
    pub priority: String,
    /// `open`, `resolved` or `closed`
    pub status: String,
    pub commander_id: Option<Uuid>,
    pub card_id: Option<Uuid>,
    pub postmortem_page_id: Option<Uuid>,
    pub created_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub resolved_at: Option<DateTime<Utc>>,
    pub alert_count: i64,
}

const INCIDENT_SELECT: &str = "SELECT i.id, i.workspace_id, i.number, i.title, i.description, i.priority, i.status, i.commander_id, i.card_id,
    i.postmortem_page_id, i.created_by, i.created_at, i.updated_at, i.resolved_at,
    (SELECT count(*) FROM ops_alerts a WHERE a.incident_id = i.id) AS alert_count FROM ops_incidents i";

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct IncidentQuery {
    /// `open` (default: open and resolved), `closed` or `all`
    pub status: Option<String>,
}

#[utoipa::path(get, operation_id = "listOpsIncidents", path = "/workspaces/{id}/ops/incidents", tag = "operations",
    params(("id" = Uuid, Path), IncidentQuery), responses((status = 200, body = Vec<IncidentOut>), (status = 400), (status = 404)), security(("bearer" = [])))]
pub(super) async fn list_incidents(
    State(s): State<AppState>,
    user: AuthUser,
    Path(ws): Path<Uuid>,
    Query(q): Query<IncidentQuery>,
) -> ApiResult<Json<Vec<IncidentOut>>> {
    ops_access(&s, user.id, ws, Role::Viewer).await?;
    let status = match q.status.as_deref().unwrap_or("open") {
        "open" => "i.status <> 'closed'",
        "closed" => "i.status = 'closed'",
        "all" => "true",
        _ => return Err(bad("status must be open, closed or all")),
    };
    let sql = format!(
        "{INCIDENT_SELECT} WHERE i.workspace_id = $1 AND {status} ORDER BY i.status = 'open' DESC, i.priority, i.created_at DESC LIMIT 500"
    );
    Ok(Json(
        sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(ws)
            .fetch_all(&s.db)
            .await?,
    ))
}

#[derive(Deserialize, ToSchema)]
pub struct IncidentBody {
    pub title: String,
    pub description: Option<String>,
    pub priority: Option<String>,
    pub commander_id: Option<Uuid>,
    /// Alerts that belong to it.
    pub alert_ids: Option<Vec<Uuid>>,
    pub stakeholder_ids: Option<Vec<Uuid>>,
}

async fn incident_update(
    s: &AppState,
    incident: Uuid,
    kind: &str,
    message: &str,
    author: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO ops_incident_updates (id, incident_id, kind, message, author_id) VALUES ($1,$2,$3,$4,$5)",
    )
    .bind(Uuid::new_v4())
    .bind(incident)
    .bind(kind)
    .bind(message.chars().take(5000).collect::<String>())
    .bind(author)
    .execute(&s.db)
    .await?;
    sqlx::query("UPDATE ops_incidents SET updated_at = now() WHERE id = $1")
        .bind(incident)
        .execute(&s.db)
        .await?;
    Ok(())
}

/// Tells the commander and the stakeholders (except whoever did it).
async fn tell_incident(s: &AppState, incident: Uuid, actor: Uuid, text: &str) -> ApiResult<()> {
    let (ws, number, title, commander): (Uuid, i32, String, Option<Uuid>) = sqlx::query_as(
        "SELECT workspace_id, number, title, commander_id FROM ops_incidents WHERE id = $1",
    )
    .bind(incident)
    .fetch_one(&s.db)
    .await?;
    let mut people: Vec<Uuid> = sqlx::query_as::<_, (Uuid,)>(
        "SELECT user_id FROM ops_incident_stakeholders WHERE incident_id = $1",
    )
    .bind(incident)
    .fetch_all(&s.db)
    .await?
    .into_iter()
    .map(|r| r.0)
    .collect();
    people.extend(commander);
    people.sort();
    people.dedup();
    let url = incident_url(s, ws, number).await?;
    for p in people.into_iter().filter(|p| *p != actor) {
        page(
            s,
            p,
            ws,
            "ops_incident",
            ("ops_incident", incident),
            &format!("Incident #{number} {title}: {text}"),
            &url,
        )
        .await;
    }
    Ok(())
}

async fn attach_alert(
    s: &AppState,
    ws: Uuid,
    incident: Uuid,
    number: i32,
    alert: Uuid,
    actor: Uuid,
) -> ApiResult<()> {
    let done =
        sqlx::query("UPDATE ops_alerts SET incident_id = $2 WHERE id = $1 AND workspace_id = $3")
            .bind(alert)
            .bind(incident)
            .bind(ws)
            .execute(&s.db)
            .await?
            .rows_affected();
    if done == 0 {
        return Err(bad("alert not found in this workspace"));
    }
    ops::log(s, alert, "incident", &format!("#{number}"), Some(actor)).await?;
    let (an, msg): (i32, String) =
        sqlx::query_as("SELECT number, message FROM ops_alerts WHERE id = $1")
            .bind(alert)
            .fetch_one(&s.db)
            .await?;
    incident_update(
        s,
        incident,
        "alert",
        &format!("Alert #{an}: {msg}"),
        Some(actor),
    )
    .await?;
    Ok(())
}

async fn open_incident(s: &AppState, ws: Uuid, actor: Uuid, b: IncidentBody) -> ApiResult<Uuid> {
    short(&b.title, 255, "title")?;
    let priority = b.priority.unwrap_or_else(|| "P2".into());
    if !valid_priority(&priority) {
        return Err(bad("priority must be P1 to P5"));
    }
    let description = b.description.unwrap_or_default();
    if description.chars().count() > 20_000 {
        return Err(bad("the description is too long"));
    }
    let stakeholders = b.stakeholder_ids.unwrap_or_default();
    if stakeholders.len() > 100 {
        return Err(bad("at most 100 stakeholders"));
    }
    let mut named = stakeholders.clone();
    named.extend(b.commander_id);
    check_people(s, ws, &named).await?;
    let id = Uuid::new_v4();
    let mut tx = s.db.begin().await?;
    let (number,): (i32,) = sqlx::query_as(
        "UPDATE workspaces SET next_incident_number = next_incident_number + 1 WHERE id = $1 RETURNING next_incident_number - 1",
    )
    .bind(ws)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO ops_incidents (id, workspace_id, number, title, description, priority, commander_id, created_by)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(id)
    .bind(ws)
    .bind(number)
    .bind(b.title.trim())
    .bind(description.trim())
    .bind(&priority)
    .bind(b.commander_id)
    .bind(actor)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO ops_incident_stakeholders (incident_id, user_id) SELECT $1, u FROM unnest($2::uuid[]) u ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(&stakeholders)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    incident_update(s, id, "created", b.title.trim(), Some(actor)).await?;
    for a in b.alert_ids.unwrap_or_default().into_iter().take(100) {
        attach_alert(s, ws, id, number, a, actor).await?;
    }
    tell_incident(s, id, actor, &format!("opened ({priority})")).await?;
    s.hub.publish(
        ops_room(ws),
        serde_json::json!({"t": "incident", "id": id}).to_string(),
    );
    Ok(id)
}

#[utoipa::path(post, operation_id = "createOpsIncident", path = "/workspaces/{id}/ops/incidents", tag = "operations",
    params(("id" = Uuid, Path)), request_body = IncidentBody, responses((status = 200, body = IncidentDetail), (status = 400), (status = 403)), security(("bearer" = [])))]
pub(super) async fn create_incident(
    State(s): State<AppState>,
    user: AuthUser,
    Path(ws): Path<Uuid>,
    Json(b): Json<IncidentBody>,
) -> ApiResult<Json<IncidentDetail>> {
    ops_access(&s, user.id, ws, Role::Member).await?;
    let id = open_incident(&s, ws, user.id, b).await?;
    Ok(Json(incident_detail(&s, id).await?))
}

#[derive(Deserialize, ToSchema, Default)]
pub struct AlertIncidentBody {
    /// Defaults to the alert's message.
    pub title: Option<String>,
}

/// Declares an incident for an alert (it is linked, and its priority carried over).
#[utoipa::path(post, operation_id = "createIncidentFromAlert", path = "/ops/alerts/{id}/incident", tag = "operations",
    params(("id" = Uuid, Path)), request_body = AlertIncidentBody, responses((status = 200, body = IncidentDetail), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn alert_incident(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<AlertIncidentBody>,
) -> ApiResult<Json<IncidentDetail>> {
    let ws = ops_scoped(&s, user.id, "ops_alerts", id, Role::Member).await?;
    let a = alert_out(&s, id).await?;
    let iid = open_incident(
        &s,
        ws,
        user.id,
        IncidentBody {
            title: b
                .title
                .filter(|t| !t.trim().is_empty())
                .unwrap_or(a.message),
            description: Some(a.description),
            priority: Some(a.priority),
            commander_id: Some(user.id),
            alert_ids: Some(vec![id]),
            stakeholder_ids: None,
        },
    )
    .await?;
    Ok(Json(incident_detail(&s, iid).await?))
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct IncidentUpdateOut {
    pub id: Uuid,
    /// `created`, `update`, `status`, `alert`, `link` or `postmortem`
    pub kind: String,
    pub message: String,
    pub author_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

#[derive(Serialize, ToSchema)]
pub struct IncidentDetail {
    #[serde(flatten)]
    pub incident: IncidentOut,
    pub updates: Vec<IncidentUpdateOut>,
    pub alerts: Vec<AlertOut>,
    pub stakeholder_ids: Vec<Uuid>,
    /// The linked issue's key (`ACME-12`).
    pub card_key: Option<String>,
    /// Where the post-incident review lives: the wiki space key and the page number.
    pub postmortem_space_key: Option<String>,
    pub postmortem_page_number: Option<i32>,
}

async fn incident_detail(s: &AppState, id: Uuid) -> ApiResult<IncidentDetail> {
    let sql = format!("{INCIDENT_SELECT} WHERE i.id = $1");
    let incident: IncidentOut = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_one(&s.db)
        .await?;
    let updates = sqlx::query_as(
        "SELECT id, kind, message, author_id, created_at FROM ops_incident_updates WHERE incident_id = $1 ORDER BY created_at, id",
    )
    .bind(id)
    .fetch_all(&s.db)
    .await?;
    let sql = format!(
        "SELECT {ALERT_COLS} FROM ops_alerts WHERE incident_id = $1 ORDER BY created_at LIMIT 200"
    );
    let alerts = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_all(&s.db)
        .await?;
    let stakeholder_ids = sqlx::query_as::<_, (Uuid,)>(
        "SELECT user_id FROM ops_incident_stakeholders WHERE incident_id = $1",
    )
    .bind(id)
    .fetch_all(&s.db)
    .await?
    .into_iter()
    .map(|r| r.0)
    .collect();
    let card_key = match incident.card_id {
        Some(c) => sqlx::query_as::<_, (String,)>(
            "SELECT w.key_prefix || '-' || c.number FROM cards c JOIN workspaces w ON w.id = c.workspace_id WHERE c.id = $1 AND c.deleted_at IS NULL",
        )
        .bind(c)
        .fetch_optional(&s.db)
        .await?
        .map(|r| r.0),
        None => None,
    };
    let page: Option<(String, i32)> = match incident.postmortem_page_id {
        Some(p) => sqlx::query_as(
            "SELECT sp.key, pg.number FROM pages pg JOIN wiki_spaces sp ON sp.id = pg.space_id WHERE pg.id = $1 AND pg.deleted_at IS NULL",
        )
        .bind(p)
        .fetch_optional(&s.db)
        .await?,
        None => None,
    };
    Ok(IncidentDetail {
        incident,
        updates,
        alerts,
        stakeholder_ids,
        card_key,
        postmortem_space_key: page.as_ref().map(|p| p.0.clone()),
        postmortem_page_number: page.map(|p| p.1),
    })
}

#[utoipa::path(get, operation_id = "getOpsIncident", path = "/ops/incidents/{id}", tag = "operations",
    params(("id" = Uuid, Path)), responses((status = 200, body = IncidentDetail), (status = 404)), security(("bearer" = [])))]
pub(super) async fn get_incident(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<IncidentDetail>> {
    ops_scoped(&s, user.id, "ops_incidents", id, Role::Viewer).await?;
    Ok(Json(incident_detail(&s, id).await?))
}

#[utoipa::path(get, operation_id = "getOpsIncidentByNumber", path = "/workspaces/{id}/ops/incidents/by-number/{number}", tag = "operations",
    params(("id" = Uuid, Path), ("number" = i32, Path)), responses((status = 200, body = IncidentDetail), (status = 404)), security(("bearer" = [])))]
pub(super) async fn incident_by_number(
    State(s): State<AppState>,
    user: AuthUser,
    Path((ws, number)): Path<(Uuid, i32)>,
) -> ApiResult<Json<IncidentDetail>> {
    ops_access(&s, user.id, ws, Role::Viewer).await?;
    let row: Option<(Uuid,)> =
        sqlx::query_as("SELECT id FROM ops_incidents WHERE workspace_id = $1 AND number = $2")
            .bind(ws)
            .bind(number)
            .fetch_optional(&s.db)
            .await?;
    let (id,) = row.ok_or(ApiError::NotFound)?;
    Ok(Json(incident_detail(&s, id).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct IncidentPatch {
    pub title: Option<String>,
    pub description: Option<String>,
    pub priority: Option<String>,
    /// `open`, `resolved` or `closed`
    pub status: Option<String>,
    pub commander_id: Option<Uuid>,
    /// Link an issue (`ACME-12` style tracking work); with `unlink_card` to remove it.
    pub card_id: Option<Uuid>,
    pub unlink_card: Option<bool>,
}

#[utoipa::path(patch, operation_id = "updateOpsIncident", path = "/ops/incidents/{id}", tag = "operations",
    params(("id" = Uuid, Path)), request_body = IncidentPatch, responses((status = 200, body = IncidentDetail), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
pub(super) async fn update_incident(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<IncidentPatch>,
) -> ApiResult<Json<IncidentDetail>> {
    let ws = ops_scoped(&s, user.id, "ops_incidents", id, Role::Member).await?;
    if let Some(t) = &b.title {
        short(t, 255, "title")?;
    }
    if b.description
        .as_ref()
        .is_some_and(|d| d.chars().count() > 20_000)
    {
        return Err(bad("the description is too long"));
    }
    if b.priority.as_deref().is_some_and(|p| !valid_priority(p)) {
        return Err(bad("priority must be P1 to P5"));
    }
    if let Some(c) = b.commander_id {
        check_people(&s, ws, &[c]).await?;
    }
    if let Some(card) = b.card_id {
        // Only an issue of this workspace that the caller can see.
        let scope = require_card_role(&s.db, user.id, card, Role::Viewer).await?;
        if scope.workspace_id != ws {
            return Err(bad("the issue is in another workspace"));
        }
    }
    let before: (String,) = sqlx::query_as("SELECT status FROM ops_incidents WHERE id = $1")
        .bind(id)
        .fetch_one(&s.db)
        .await?;
    if let Some(st) = &b.status {
        if !matches!(st.as_str(), "open" | "resolved" | "closed") {
            return Err(bad("status must be open, resolved or closed"));
        }
    }
    sqlx::query(
        "UPDATE ops_incidents SET title = COALESCE($2, title), description = COALESCE($3, description),
                priority = COALESCE($4, priority), status = COALESCE($5, status), commander_id = COALESCE($6, commander_id),
                card_id = CASE WHEN $8 THEN NULL ELSE COALESCE($7, card_id) END,
                resolved_at = CASE WHEN $5 = 'open' THEN NULL WHEN $5 IN ('resolved','closed') AND resolved_at IS NULL THEN now() ELSE resolved_at END,
                updated_at = now()
          WHERE id = $1",
    )
    .bind(id)
    .bind(b.title.as_deref().map(str::trim))
    .bind(b.description.as_deref().map(str::trim))
    .bind(&b.priority)
    .bind(&b.status)
    .bind(b.commander_id)
    .bind(b.card_id)
    .bind(b.unlink_card == Some(true))
    .execute(&s.db)
    .await?;
    if let Some(st) = b.status.as_ref().filter(|st| **st != before.0) {
        incident_update(&s, id, "status", st, Some(user.id)).await?;
        tell_incident(&s, id, user.id, &format!("status is now {st}")).await?;
    }
    if b.card_id.is_some() {
        incident_update(&s, id, "link", "issue linked", Some(user.id)).await?;
    }
    s.hub.publish(
        ops_room(ws),
        serde_json::json!({"t": "incident", "id": id}).to_string(),
    );
    Ok(Json(incident_detail(&s, id).await?))
}

/// An update for stakeholders: it goes on the timeline and to everyone following the incident.
#[utoipa::path(post, operation_id = "postOpsIncidentUpdate", path = "/ops/incidents/{id}/updates", tag = "operations",
    params(("id" = Uuid, Path)), request_body = OpsTextBody, responses((status = 200, body = IncidentDetail), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
pub(super) async fn post_incident_update(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<OpsTextBody>,
) -> ApiResult<Json<IncidentDetail>> {
    ops_scoped(&s, user.id, "ops_incidents", id, Role::Member).await?;
    short(&b.text, 5000, "update")?;
    incident_update(&s, id, "update", b.text.trim(), Some(user.id)).await?;
    tell_incident(&s, id, user.id, b.text.trim()).await?;
    Ok(Json(incident_detail(&s, id).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct StakeholdersBody {
    pub user_ids: Vec<Uuid>,
}

#[utoipa::path(put, operation_id = "putOpsIncidentStakeholders", path = "/ops/incidents/{id}/stakeholders", tag = "operations",
    params(("id" = Uuid, Path)), request_body = StakeholdersBody, responses((status = 200, body = IncidentDetail), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn put_stakeholders(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<StakeholdersBody>,
) -> ApiResult<Json<IncidentDetail>> {
    let ws = ops_scoped(&s, user.id, "ops_incidents", id, Role::Member).await?;
    if b.user_ids.len() > 100 {
        return Err(bad("at most 100 stakeholders"));
    }
    check_people(&s, ws, &b.user_ids).await?;
    let mut tx = s.db.begin().await?;
    sqlx::query("DELETE FROM ops_incident_stakeholders WHERE incident_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO ops_incident_stakeholders (incident_id, user_id) SELECT $1, u FROM unnest($2::uuid[]) u ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(&b.user_ids)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(incident_detail(&s, id).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct LinkAlertBody {
    pub alert_id: Uuid,
}

#[utoipa::path(post, operation_id = "linkOpsIncidentAlert", path = "/ops/incidents/{id}/alerts", tag = "operations",
    params(("id" = Uuid, Path)), request_body = LinkAlertBody, responses((status = 200, body = IncidentDetail), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn link_alert(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<LinkAlertBody>,
) -> ApiResult<Json<IncidentDetail>> {
    let ws = ops_scoped(&s, user.id, "ops_incidents", id, Role::Member).await?;
    let (number,): (i32,) = sqlx::query_as("SELECT number FROM ops_incidents WHERE id = $1")
        .bind(id)
        .fetch_one(&s.db)
        .await?;
    attach_alert(&s, ws, id, number, b.alert_id, user.id).await?;
    Ok(Json(incident_detail(&s, id).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct PostmortemBody {
    /// The wiki space to write the review in.
    pub space_id: Uuid,
}

/// Writes a post-incident review as a wiki page: summary, the timeline and the alerts filled in,
/// root cause and actions left for the team. The page is the caller's, under the space's rules.
#[utoipa::path(post, operation_id = "createOpsPostmortem", path = "/ops/incidents/{id}/postmortem", tag = "operations",
    params(("id" = Uuid, Path)), request_body = PostmortemBody, responses((status = 200, body = IncidentDetail), (status = 400), (status = 403), (status = 404), (status = 409)), security(("bearer" = [])))]
async fn create_postmortem(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<PostmortemBody>,
) -> ApiResult<Json<IncidentDetail>> {
    ops_scoped(&s, user.id, "ops_incidents", id, Role::Member).await?;
    let d = incident_detail(&s, id).await?;
    if d.postmortem_page_number.is_some() {
        return Err(ApiError::Conflict);
    }
    let names: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id, first_name || ' ' || last_name FROM users WHERE id = ANY($1)")
            .bind(
                d.updates
                    .iter()
                    .filter_map(|u| u.author_id)
                    .chain(d.incident.commander_id)
                    .collect::<Vec<_>>(),
            )
            .fetch_all(&s.db)
            .await?;
    let name = |u: Option<Uuid>| {
        u.and_then(|u| names.iter().find(|n| n.0 == u).map(|n| n.1.clone()))
            .unwrap_or_else(|| "—".into())
    };
    let i = &d.incident;
    let mut md = format!(
        "## Summary\n\n{}\n\n## Facts\n\n- Incident: #{} {}\n- Priority: {}\n- Commander: {}\n- Opened: {}\n- Resolved: {}\n\n## Timeline\n\n",
        if i.description.is_empty() { "_What happened, in a few sentences._".to_owned() } else { i.description.clone() },
        i.number,
        i.title,
        i.priority,
        name(i.commander_id),
        i.created_at.format("%Y-%m-%d %H:%M UTC"),
        i.resolved_at.map_or("—".into(), |r| r.format("%Y-%m-%d %H:%M UTC").to_string()),
    );
    for u in &d.updates {
        md.push_str(&format!(
            "- {} · {} · {}: {}\n",
            u.created_at.format("%Y-%m-%d %H:%M"),
            name(u.author_id),
            u.kind,
            u.message.replace('\n', " ")
        ));
    }
    md.push_str("\n## Alerts\n\n");
    if d.alerts.is_empty() {
        md.push_str("- none\n");
    }
    for a in &d.alerts {
        md.push_str(&format!(
            "- #{} [{}] {} ({} times)\n",
            a.number, a.priority, a.message, a.occurrences
        ));
    }
    md.push_str("\n## Root cause\n\n_Why did it happen?_\n\n## What went well\n\n- \n\n## What went wrong\n\n- \n\n## Action items\n\n- [ ] \n");
    let body = rich::from_markdown(&md).map_err(ApiError::BadRequest)?;
    let page = crate::routes::wiki::create_page_for(
        &s,
        user.id,
        b.space_id,
        crate::routes::wiki::PageBody {
            title: format!("Post-incident review: #{} {}", i.number, i.title)
                .chars()
                .take(255)
                .collect(),
            parent_id: None,
            body: Some(body),
            kind: None,
        },
    )
    .await?;
    sqlx::query("UPDATE ops_incidents SET postmortem_page_id = $2 WHERE id = $1")
        .bind(id)
        .bind(page.id)
        .execute(&s.db)
        .await?;
    incident_update(
        &s,
        id,
        "postmortem",
        "post-incident review written",
        Some(user.id),
    )
    .await?;
    Ok(Json(incident_detail(&s, id).await?))
}

// ---- live ---------------------------------------------------------------------------------------

/// Live changes of the workspace's alerts and incidents as server-sent events
/// (`{"t":"alert"|"incident","id":…}`); lists reload on them.
#[utoipa::path(get, operation_id = "opsEvents", path = "/workspaces/{id}/ops/events", tag = "operations",
    params(("id" = Uuid, Path)),
    responses((status = 200, description = "text/event-stream"), (status = 404), (status = 429)), security(("bearer" = [])))]
async fn ops_events(
    State(s): State<AppState>,
    user: AuthUser,
    Path(ws): Path<Uuid>,
) -> ApiResult<impl axum::response::IntoResponse> {
    ops_access(&s, user.id, ws, Role::Viewer).await?;
    let permit = s
        .hub
        .open_stream(user.id)
        .ok_or(ApiError::TooManyRequests)?;
    let state = s.clone();
    let allowed = move || {
        let state = state.clone();
        async move {
            crate::security::auth::still_valid(&state.db, &user).await
                && ops_access(&state, user.id, ws, Role::Viewer).await.is_ok()
        }
    };
    let stream = crate::services::hub::live_stream(
        s.hub.clone(),
        ops_room(ws),
        permit,
        r#"{"t":"changed"}"#,
        std::time::Duration::from_secs(10 * 60),
        allowed,
    );
    Ok((
        [
            (axum::http::header::CACHE_CONTROL, "no-store, no-transform"),
            (
                axum::http::HeaderName::from_static("x-accel-buffering"),
                "no",
            ),
        ],
        axum::response::sse::Sse::new(stream).keep_alive(axum::response::sse::KeepAlive::default()),
    ))
}
