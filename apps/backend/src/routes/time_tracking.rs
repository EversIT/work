//! Time tracking on issues, as in Jira: an original estimate, the time remaining, and worklogs.
//! Logging work lowers the remaining time unless the person says what is left.

use axum::{
    extract::{Path, State},
    Json,
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use crate::{
    error::{ApiError, ApiResult},
    security::auth::AuthUser,
    security::authz::{require_card_role, Role},
    state::AppState,
};

/// A week of work, the most one worklog may hold.
const MAX_MINUTES: i32 = 10_080;
const MAX_ESTIMATE: i32 = 600_000;

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(get_time, put_estimate))
        .routes(routes!(add_worklog))
        .routes(routes!(delete_worklog))
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct WorklogOut {
    pub id: Uuid,
    pub author_id: Option<Uuid>,
    pub author_name: Option<String>,
    pub minutes: i32,
    pub started_on: NaiveDate,
    pub comment: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Serialize, ToSchema)]
pub struct TimeOut {
    /// What the work was estimated to take, in minutes.
    pub original_minutes: Option<i32>,
    /// What is left to do, in minutes.
    pub remaining_minutes: Option<i32>,
    /// All logged work, in minutes.
    pub spent_minutes: i64,
    pub worklogs: Vec<WorklogOut>,
}

async fn load(s: &AppState, card: Uuid) -> ApiResult<TimeOut> {
    let est: Option<(Option<i32>, Option<i32>)> = sqlx::query_as(
        "SELECT original_minutes, remaining_minutes FROM card_time WHERE card_id = $1",
    )
    .bind(card)
    .fetch_optional(&s.db)
    .await?;
    let worklogs: Vec<WorklogOut> = sqlx::query_as(
        "SELECT w.id, w.author_id, trim(u.first_name || ' ' || u.last_name) AS author_name,
                w.minutes, w.started_on, w.comment, w.created_at
           FROM worklogs w LEFT JOIN users u ON u.id = w.author_id
          WHERE w.card_id = $1
          ORDER BY w.started_on DESC, w.created_at DESC",
    )
    .bind(card)
    .fetch_all(&s.db)
    .await?;
    let (original_minutes, remaining_minutes) = est.unwrap_or((None, None));
    Ok(TimeOut {
        original_minutes,
        remaining_minutes,
        spent_minutes: worklogs.iter().map(|w| i64::from(w.minutes)).sum(),
        worklogs,
    })
}

/// The estimate and the work logged on an issue.
#[utoipa::path(get, operation_id = "getCardTime", path = "/cards/{id}/time", tag = "cards",
    params(("id" = Uuid, Path)), responses((status = 200, body = TimeOut), (status = 404)), security(("bearer" = [])))]
async fn get_time(
    State(s): State<AppState>,
    user: AuthUser,
    Path(card): Path<Uuid>,
) -> ApiResult<Json<TimeOut>> {
    require_card_role(&s.db, user.id, card, Role::Viewer).await?;
    Ok(Json(load(&s, card).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct EstimateBody {
    /// `null` clears it.
    pub original_minutes: Option<i32>,
    /// `null` clears it.
    pub remaining_minutes: Option<i32>,
}

fn estimate(v: Option<i32>, what: &str) -> ApiResult<Option<i32>> {
    match v {
        Some(m) if !(0..=MAX_ESTIMATE).contains(&m) => {
            Err(ApiError::BadRequest(format!("{what} is out of range")))
        }
        other => Ok(other),
    }
}

/// Sets the estimate of an issue.
#[utoipa::path(put, operation_id = "putCardEstimate", path = "/cards/{id}/time", tag = "cards",
    params(("id" = Uuid, Path)), request_body = EstimateBody,
    responses((status = 200, body = TimeOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn put_estimate(
    State(s): State<AppState>,
    user: AuthUser,
    Path(card): Path<Uuid>,
    Json(b): Json<EstimateBody>,
) -> ApiResult<Json<TimeOut>> {
    require_card_role(&s.db, user.id, card, Role::Member).await?;
    let original = estimate(b.original_minutes, "original_minutes")?;
    let remaining = estimate(b.remaining_minutes, "remaining_minutes")?;
    sqlx::query(
        "INSERT INTO card_time (card_id, original_minutes, remaining_minutes) VALUES ($1,$2,$3)
         ON CONFLICT (card_id) DO UPDATE
            SET original_minutes = EXCLUDED.original_minutes,
                remaining_minutes = EXCLUDED.remaining_minutes",
    )
    .bind(card)
    .bind(original)
    .bind(remaining)
    .execute(&s.db)
    .await?;
    Ok(Json(load(&s, card).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct WorklogBody {
    pub minutes: i32,
    /// The day the work was done; today when left out.
    pub started_on: Option<NaiveDate>,
    pub comment: Option<String>,
    /// What is left after this work; without it the remaining time shrinks by the work.
    pub remaining_minutes: Option<i32>,
}

/// Books work on an issue and takes it off what remains. Shared with automations.
pub(crate) async fn log_work(
    s: &AppState,
    card: Uuid,
    author: Uuid,
    minutes: i32,
    day: NaiveDate,
    comment: &str,
    remaining: Option<i32>,
) -> ApiResult<()> {
    if !(1..=MAX_MINUTES).contains(&minutes) {
        return Err(ApiError::BadRequest(
            "minutes must be between 1 minute and a week".into(),
        ));
    }
    let mut tx = s.db.begin().await?;
    sqlx::query(
        "INSERT INTO worklogs (id, card_id, author_id, minutes, started_on, comment)
         VALUES ($1,$2,$3,$4,$5,$6)",
    )
    .bind(Uuid::new_v4())
    .bind(card)
    .bind(author)
    .bind(minutes)
    .bind(day)
    .bind(comment)
    .execute(&mut *tx)
    .await?;
    match remaining {
        Some(left) => {
            sqlx::query(
                "INSERT INTO card_time (card_id, remaining_minutes) VALUES ($1,$2)
                 ON CONFLICT (card_id) DO UPDATE SET remaining_minutes = EXCLUDED.remaining_minutes",
            )
            .bind(card)
            .bind(left)
            .execute(&mut *tx)
            .await?;
        }
        None => {
            sqlx::query(
                "UPDATE card_time SET remaining_minutes = GREATEST(remaining_minutes - $2, 0)
                  WHERE card_id = $1 AND remaining_minutes IS NOT NULL",
            )
            .bind(card)
            .bind(minutes)
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    Ok(())
}

/// Logs work on an issue.
#[utoipa::path(post, operation_id = "addWorklog", path = "/cards/{id}/worklogs", tag = "cards",
    params(("id" = Uuid, Path)), request_body = WorklogBody,
    responses((status = 200, body = TimeOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn add_worklog(
    State(s): State<AppState>,
    user: AuthUser,
    Path(card): Path<Uuid>,
    Json(b): Json<WorklogBody>,
) -> ApiResult<Json<TimeOut>> {
    require_card_role(&s.db, user.id, card, Role::Member).await?;
    if !(1..=MAX_MINUTES).contains(&b.minutes) {
        return Err(ApiError::BadRequest(
            "minutes must be between 1 minute and a week".into(),
        ));
    }
    let comment = b.comment.as_deref().map(str::trim).unwrap_or("");
    if comment.chars().count() > 1000 {
        return Err(ApiError::BadRequest("comment is too long".into()));
    }
    let remaining = estimate(b.remaining_minutes, "remaining_minutes")?;
    let day = b.started_on.unwrap_or_else(|| Utc::now().date_naive());
    log_work(&s, card, user.id, b.minutes, day, comment, remaining).await?;
    Ok(Json(load(&s, card).await?))
}

/// Deletes a worklog: its author may, and so may admins of the project. The remaining time gets
/// the minutes back.
#[utoipa::path(delete, operation_id = "deleteWorklog", path = "/worklogs/{id}", tag = "cards",
    params(("id" = Uuid, Path)), responses((status = 200, body = TimeOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn delete_worklog(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<TimeOut>> {
    let row: Option<(Uuid, Option<Uuid>, i32)> =
        sqlx::query_as("SELECT card_id, author_id, minutes FROM worklogs WHERE id = $1")
            .bind(id)
            .fetch_optional(&s.db)
            .await?;
    let (card, author, minutes) = row.ok_or(ApiError::NotFound)?;
    let role = require_card_role(&s.db, user.id, card, Role::Member).await;
    if author != Some(user.id) {
        // Someone else's work: only an admin may remove it.
        require_card_role(&s.db, user.id, card, Role::Admin).await?;
    } else {
        role?;
    }
    let mut tx = s.db.begin().await?;
    sqlx::query("DELETE FROM worklogs WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE card_time SET remaining_minutes = remaining_minutes + $2
          WHERE card_id = $1 AND remaining_minutes IS NOT NULL",
    )
    .bind(card)
    .bind(minutes)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(load(&s, card).await?))
}
