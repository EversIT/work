//! Approvals on issues, as in Jira Service Management: an agent asks a person to approve or
//! decline an issue (a request for access, a purchase, a change), and that person decides.

use axum::{
    extract::{Path, State},
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use crate::{
    error::{ApiError, ApiResult},
    security::auth::AuthUser,
    security::authz::{require_card_role, Role},
    services::notify::{self, NewNotification},
    state::AppState,
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_approvals, request_approval))
        .routes(routes!(decide_approval, withdraw_approval))
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct ApprovalOut {
    pub id: Uuid,
    pub approver_id: Uuid,
    pub approver_name: String,
    pub requested_by_name: Option<String>,
    /// `pending`, `approved` or `declined`
    pub status: String,
    pub comment: String,
    pub created_at: DateTime<Utc>,
    pub decided_at: Option<DateTime<Utc>>,
}

async fn load(s: &AppState, card: Uuid) -> ApiResult<Vec<ApprovalOut>> {
    Ok(sqlx::query_as(
        "SELECT a.id, a.approver_id, trim(ap.first_name || ' ' || ap.last_name) AS approver_name,
                NULLIF(trim(rq.first_name || ' ' || rq.last_name), '') AS requested_by_name,
                a.status, a.comment, a.created_at, a.decided_at
           FROM card_approvals a
           JOIN users ap ON ap.id = a.approver_id
           LEFT JOIN users rq ON rq.id = a.requested_by
          WHERE a.card_id = $1
          ORDER BY a.created_at, a.id",
    )
    .bind(card)
    .fetch_all(&s.db)
    .await?)
}

/// The approvals asked for on an issue.
#[utoipa::path(get, operation_id = "listCardApprovals", path = "/cards/{id}/approvals", tag = "cards",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<ApprovalOut>), (status = 404)), security(("bearer" = [])))]
async fn list_approvals(
    State(s): State<AppState>,
    user: AuthUser,
    Path(card): Path<Uuid>,
) -> ApiResult<Json<Vec<ApprovalOut>>> {
    require_card_role(&s.db, user.id, card, Role::Viewer).await?;
    Ok(Json(load(&s, card).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct RequestBody {
    pub approver_id: Uuid,
}

/// Asks a person to approve an issue. They are told, and must be able to see the issue.
#[utoipa::path(post, operation_id = "requestCardApproval", path = "/cards/{id}/approvals", tag = "cards",
    params(("id" = Uuid, Path)), request_body = RequestBody,
    responses((status = 200, body = Vec<ApprovalOut>), (status = 400), (status = 403), (status = 404), (status = 409)), security(("bearer" = [])))]
async fn request_approval(
    State(s): State<AppState>,
    user: AuthUser,
    Path(card): Path<Uuid>,
    Json(b): Json<RequestBody>,
) -> ApiResult<Json<Vec<ApprovalOut>>> {
    let scope = require_card_role(&s.db, user.id, card, Role::Member).await?;
    // The approver has to see the issue, or they could not judge it.
    if require_card_role(&s.db, b.approver_id, card, Role::Viewer)
        .await
        .is_err()
    {
        return Err(ApiError::BadRequest(
            "the approver has no access to this issue".into(),
        ));
    }
    let done = sqlx::query(
        "INSERT INTO card_approvals (id, card_id, approver_id, requested_by) VALUES ($1,$2,$3,$4)
         ON CONFLICT (card_id, approver_id) DO NOTHING",
    )
    .bind(Uuid::new_v4())
    .bind(card)
    .bind(b.approver_id)
    .bind(user.id)
    .execute(&s.db)
    .await?;
    if done.rows_affected() == 0 {
        return Err(ApiError::Conflict);
    }
    let (key, who): (String, String) = sqlx::query_as(
        "SELECT (SELECT w.key_prefix || '-' || c.number FROM workspaces w WHERE w.id = c.workspace_id),
                (SELECT trim(first_name || ' ' || last_name) FROM users WHERE id = $2)
           FROM cards c WHERE c.id = $1",
    )
    .bind(card)
    .bind(user.id)
    .fetch_one(&s.db)
    .await?;
    if b.approver_id != user.id {
        notify::create(
            &s,
            NewNotification {
                recipient: b.approver_id,
                workspace_id: scope.workspace_id,
                kind: "assigned",
                message: format!("{who} asks for your approval of {key}"),
                card_id: Some(card),
                color: None,
            },
        )
        .await?;
    }
    Ok(Json(load(&s, card).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct DecisionBody {
    pub approved: bool,
    pub comment: Option<String>,
}

/// The approver approves or declines. Only they can, and only while it is open.
#[utoipa::path(post, operation_id = "decideApproval", path = "/approvals/{id}/decision", tag = "cards",
    params(("id" = Uuid, Path)), request_body = DecisionBody,
    responses((status = 200, body = Vec<ApprovalOut>), (status = 400), (status = 403), (status = 404), (status = 409)), security(("bearer" = [])))]
async fn decide_approval(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<DecisionBody>,
) -> ApiResult<Json<Vec<ApprovalOut>>> {
    let row: Option<(Uuid, Uuid, Option<Uuid>, String)> = sqlx::query_as(
        "SELECT card_id, approver_id, requested_by, status FROM card_approvals WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&s.db)
    .await?;
    let Some((card, approver, requested_by, status)) = row else {
        return Err(ApiError::NotFound);
    };
    let scope = require_card_role(&s.db, user.id, card, Role::Viewer).await?;
    if approver != user.id {
        return Err(ApiError::Forbidden);
    }
    if status != "pending" {
        return Err(ApiError::Conflict);
    }
    let comment = b.comment.as_deref().map(str::trim).unwrap_or("");
    if comment.chars().count() > 1000 {
        return Err(ApiError::BadRequest("comment is too long".into()));
    }
    sqlx::query(
        "UPDATE card_approvals SET status = $2, comment = $3, decided_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(if b.approved { "approved" } else { "declined" })
    .bind(comment)
    .execute(&s.db)
    .await?;
    if let Some(asker) = requested_by.filter(|a| *a != user.id) {
        let (key, who): (String, String) = sqlx::query_as(
            "SELECT (SELECT w.key_prefix || '-' || c.number FROM workspaces w WHERE w.id = c.workspace_id),
                    (SELECT trim(first_name || ' ' || last_name) FROM users WHERE id = $2)
               FROM cards c WHERE c.id = $1",
        )
        .bind(card)
        .bind(user.id)
        .fetch_one(&s.db)
        .await?;
        notify::create(
            &s,
            NewNotification {
                recipient: asker,
                workspace_id: scope.workspace_id,
                kind: "stage_updated",
                message: format!(
                    "{who} {} {key}",
                    if b.approved { "approved" } else { "declined" }
                ),
                card_id: Some(card),
                color: None,
            },
        )
        .await?;
    }
    Ok(Json(load(&s, card).await?))
}

/// Takes back a request for approval: the one who asked, or the approver, may.
#[utoipa::path(delete, operation_id = "withdrawApproval", path = "/approvals/{id}", tag = "cards",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<ApprovalOut>), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn withdraw_approval(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<ApprovalOut>>> {
    let row: Option<(Uuid, Uuid, Option<Uuid>)> = sqlx::query_as(
        "SELECT card_id, approver_id, requested_by FROM card_approvals WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&s.db)
    .await?;
    let Some((card, approver, requested_by)) = row else {
        return Err(ApiError::NotFound);
    };
    let role = require_card_role(&s.db, user.id, card, Role::Member).await;
    if role.is_err() || (requested_by != Some(user.id) && approver != user.id) {
        return Err(ApiError::Forbidden);
    }
    sqlx::query("DELETE FROM card_approvals WHERE id = $1")
        .bind(id)
        .execute(&s.db)
        .await?;
    Ok(Json(load(&s, card).await?))
}
