//! Alerts from monitoring tools, through an API that speaks Opsgenie's Alert API v2. Tools with an
//! Opsgenie integration (Prometheus Alertmanager, Grafana, Zabbix, Uptime Kuma, …) work unchanged:
//! set their API URL to `<instance>/api/v1/ops/` and their API key to an integration's key.
//!
//! Authentication is the integration's key, as `Authorization: GenieKey <key>` (Opsgenie's form)
//! or `Bearer <key>`; it decides the workspace, team, escalation and default priority.

use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use crate::{
    error::{ApiError, ApiResult},
    security::auth::hash_token,
    services::ops::{self, valid_priority, IntegrationRow, NewAlert},
    state::AppState,
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(intake_create))
        .routes(routes!(intake_close))
        .routes(routes!(intake_acknowledge))
        .routes(routes!(intake_note))
}

struct Integration {
    id: Uuid,
    workspace_id: Uuid,
    team_id: Option<Uuid>,
    escalation_id: Option<Uuid>,
    default_priority: String,
}

async fn integration(s: &AppState, headers: &HeaderMap) -> ApiResult<Integration> {
    let raw = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .ok_or(ApiError::Unauthorized)?;
    let key = raw
        .strip_prefix("GenieKey ")
        .or_else(|| raw.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|k| k.starts_with("ops_"))
        .ok_or(ApiError::Unauthorized)?;
    let row: Option<IntegrationRow> = sqlx::query_as(
        "UPDATE ops_integrations SET last_used_at = now() WHERE token_hash = $1 AND enabled
         RETURNING id, workspace_id, team_id, escalation_id, default_priority",
    )
    .bind(hash_token(key))
    .fetch_optional(&s.db)
    .await?;
    let (id, workspace_id, team_id, escalation_id, default_priority) =
        row.ok_or(ApiError::Unauthorized)?;
    Ok(Integration {
        id,
        workspace_id,
        team_id,
        escalation_id,
        default_priority,
    })
}

/// What Opsgenie answers: the request is taken, processed asynchronously.
#[derive(Serialize, ToSchema)]
pub struct Accepted {
    pub result: String,
    pub took: f64,
    #[serde(rename = "requestId")]
    pub request_id: Uuid,
}

fn accepted() -> (StatusCode, Json<Accepted>) {
    (
        StatusCode::ACCEPTED,
        Json(Accepted {
            result: "Request will be processed".into(),
            took: 0.0,
            request_id: Uuid::new_v4(),
        }),
    )
}

#[derive(Deserialize, ToSchema)]
pub struct IntakeAlert {
    pub message: String,
    pub alias: Option<String>,
    pub description: Option<String>,
    pub tags: Option<Vec<String>>,
    /// Key/value pairs; values that are not text are kept as JSON text.
    #[schema(value_type = Option<Object>)]
    pub details: Option<Map<String, Value>>,
    pub entity: Option<String>,
    pub source: Option<String>,
    /// `P1` (critical) to `P5` (informational).
    pub priority: Option<String>,
    pub note: Option<String>,
}

#[utoipa::path(post, operation_id = "intakeCreateAlert", path = "/ops/v2/alerts", tag = "operations-intake",
    request_body = IntakeAlert, responses((status = 202, body = Accepted), (status = 400), (status = 401)))]
async fn intake_create(
    State(s): State<AppState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> ApiResult<(StatusCode, Json<Accepted>)> {
    // The key first: nobody learns anything about the body's rules without one.
    let i = integration(&s, &headers).await?;
    let b: IntakeAlert = serde_json::from_slice(&body)
        .map_err(|e| ApiError::BadRequest(format!("invalid alert: {e}")))?;
    let priority = b
        .priority
        .map(|p| p.trim().to_uppercase())
        .filter(|p| valid_priority(p))
        .unwrap_or(i.default_priority);
    ops::raise(
        &s,
        NewAlert {
            workspace_id: i.workspace_id,
            message: b.message,
            alias: b.alias,
            description: b.description.unwrap_or_default(),
            priority: Some(priority),
            source: b.source.unwrap_or_default(),
            entity: b.entity.unwrap_or_default(),
            tags: b.tags.unwrap_or_default(),
            details: b.details.unwrap_or_default(),
            integration_id: Some(i.id),
            team_id: i.team_id,
            escalation_id: i.escalation_id,
            actor: None,
            note: b.note,
        },
    )
    .await?;
    Ok(accepted())
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct IdentifierQuery {
    /// `id` (default; the alert's id or its number), `alias` or `tiny` (its number).
    #[serde(rename = "identifierType")]
    pub identifier_type: Option<String>,
}

#[derive(Deserialize, ToSchema, Default)]
pub struct IntakeAction {
    pub note: Option<String>,
    pub source: Option<String>,
    pub user: Option<String>,
}

/// The open (or, by id, any) alert of the integration's workspace the identifier names.
async fn find(s: &AppState, ws: Uuid, ident: &str, kind: Option<&str>) -> ApiResult<Uuid> {
    let row: Option<(Uuid,)> = match kind.unwrap_or("id") {
        "alias" => sqlx::query_as(
            "SELECT id FROM ops_alerts WHERE workspace_id = $1 AND alias = $2 AND status = 'open'",
        )
        .bind(ws)
        .bind(ident)
        .fetch_optional(&s.db)
        .await?,
        "id" | "tiny" => {
            if let Ok(id) = Uuid::parse_str(ident) {
                sqlx::query_as("SELECT id FROM ops_alerts WHERE workspace_id = $1 AND id = $2")
                    .bind(ws)
                    .bind(id)
                    .fetch_optional(&s.db)
                    .await?
            } else if let Ok(n) = ident.parse::<i32>() {
                sqlx::query_as("SELECT id FROM ops_alerts WHERE workspace_id = $1 AND number = $2")
                    .bind(ws)
                    .bind(n)
                    .fetch_optional(&s.db)
                    .await?
            } else {
                None
            }
        }
        _ => {
            return Err(ApiError::BadRequest(
                "identifierType must be id, alias or tiny".into(),
            ))
        }
    };
    row.map(|r| r.0).ok_or(ApiError::NotFound)
}

fn note_of(b: &IntakeAction) -> String {
    let mut n = b.note.clone().unwrap_or_default();
    for who in [&b.user, &b.source].into_iter().flatten() {
        if !who.trim().is_empty() {
            n = format!("{n} ({})", who.trim()).trim().to_owned();
        }
    }
    n
}

#[utoipa::path(post, operation_id = "intakeCloseAlert", path = "/ops/v2/alerts/{identifier}/close", tag = "operations-intake",
    params(("identifier" = String, Path), IdentifierQuery), request_body = IntakeAction,
    responses((status = 202, body = Accepted), (status = 401), (status = 404)))]
async fn intake_close(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(ident): Path<String>,
    Query(q): Query<IdentifierQuery>,
    body: Option<Json<IntakeAction>>,
) -> ApiResult<(StatusCode, Json<Accepted>)> {
    let i = integration(&s, &headers).await?;
    let b = body.map(|b| b.0).unwrap_or_default();
    match find(&s, i.workspace_id, &ident, q.identifier_type.as_deref()).await {
        Ok(id) => ops::close(&s, id, None, &note_of(&b)).await?,
        // Closing what is not (or no longer) open is a success, as for Opsgenie: a resolved
        // notification may arrive twice.
        Err(ApiError::NotFound) => {}
        Err(e) => return Err(e),
    }
    Ok(accepted())
}

#[utoipa::path(post, operation_id = "intakeAcknowledgeAlert", path = "/ops/v2/alerts/{identifier}/acknowledge", tag = "operations-intake",
    params(("identifier" = String, Path), IdentifierQuery), request_body = IntakeAction,
    responses((status = 202, body = Accepted), (status = 401), (status = 404)))]
async fn intake_acknowledge(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(ident): Path<String>,
    Query(q): Query<IdentifierQuery>,
    body: Option<Json<IntakeAction>>,
) -> ApiResult<(StatusCode, Json<Accepted>)> {
    let i = integration(&s, &headers).await?;
    let b = body.map(|b| b.0).unwrap_or_default();
    let id = find(&s, i.workspace_id, &ident, q.identifier_type.as_deref()).await?;
    ops::acknowledge(&s, id, None, &note_of(&b)).await?;
    Ok(accepted())
}

#[derive(Deserialize, ToSchema)]
pub struct IntakeNote {
    pub note: String,
    pub user: Option<String>,
}

#[utoipa::path(post, operation_id = "intakeNoteAlert", path = "/ops/v2/alerts/{identifier}/notes", tag = "operations-intake",
    params(("identifier" = String, Path), IdentifierQuery), request_body = IntakeNote,
    responses((status = 202, body = Accepted), (status = 400), (status = 401), (status = 404)))]
async fn intake_note(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(ident): Path<String>,
    Query(q): Query<IdentifierQuery>,
    Json(b): Json<IntakeNote>,
) -> ApiResult<(StatusCode, Json<Accepted>)> {
    let i = integration(&s, &headers).await?;
    if b.note.trim().is_empty() {
        return Err(ApiError::BadRequest("note is required".into()));
    }
    let id = find(&s, i.workspace_id, &ident, q.identifier_type.as_deref()).await?;
    let note = note_of(&IntakeAction {
        note: Some(b.note),
        source: None,
        user: b.user,
    });
    ops::log(&s, id, "note", &note, None).await?;
    Ok(accepted())
}
