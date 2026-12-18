//! Service desks over HTTP: the settings of a desk (portal access, its addresses, customers,
//! connected mailboxes) for the board's admins, and the portal where signed-in users raise and
//! follow their requests. See `services::service_desk` for the rules.

use axum::{
    extract::{Path, Query, State},
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::types::Json as SqlJson;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use super::OkOut;
use crate::{
    domain::rich,
    error::{ApiError, ApiResult},
    security::{
        auth::AuthUser,
        authz::{list_access, require_card_role, Role},
    },
    services::{
        mailer,
        service_desk::{
            self as desk, add_customer_comment, candidate_desks, create_request, load_desk,
            mailbox, portal_role, request_of, Desk, NewRequest, PortalRole,
        },
    },
    state::AppState,
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(get_settings, update_settings))
        .routes(routes!(list_customers, add_customer))
        .routes(routes!(remove_customer))
        .routes(routes!(list_mailboxes, add_mailbox))
        .routes(routes!(update_mailbox, delete_mailbox))
        .routes(routes!(card_request))
        .routes(routes!(portal_desks))
        .routes(routes!(portal_desk))
        .routes(routes!(portal_create_request))
        .routes(routes!(portal_requests))
        .routes(routes!(portal_request))
        .routes(routes!(portal_comment))
}

fn bad(m: impl Into<String>) -> ApiError {
    ApiError::BadRequest(m.into())
}

// ---- settings (board admins) ------------------------------------------------------------------

#[derive(Serialize, ToSchema)]
pub struct DeskSettings {
    pub list_id: Uuid,
    /// `everyone` (every signed-in user) or `customers` (only users with the customer role).
    pub portal_access: String,
    pub portal_intro: String,
    /// The local part of the desk's own address, if it has one.
    pub email_local: Option<String>,
    /// The desk's own address (`support@help.example.com`).
    pub email_address: Option<String>,
    /// The instance has a mail domain for desks, so desks can have an address of their own.
    pub email_domain: Option<String>,
    /// Mail from senders without portal access still opens requests.
    pub email_open: bool,
    /// Outgoing mail is configured: reporters hear about replies and status changes.
    pub mail_enabled: bool,
    /// Mailboxes of the customer's own mail server can be connected (needs `WORK_ENCRYPTION_KEY`).
    pub mailboxes_available: bool,
    /// Minutes within which an agent should first answer a request; `null`: no target.
    pub sla_first_response_minutes: Option<i32>,
    /// Minutes within which a request should be resolved; `null`: no target.
    pub sla_resolution_minutes: Option<i32>,
}

async fn settings_of(s: &AppState, d: &Desk) -> DeskSettings {
    let cfg = s.config.service_desk_mail.as_ref();
    DeskSettings {
        list_id: d.list_id,
        portal_access: d.portal_access.clone(),
        portal_intro: d.portal_intro.clone(),
        email_local: d.email_local.clone(),
        email_address: cfg.zip(d.email_local.as_ref()).map(|(c, l)| c.address(l)),
        email_domain: cfg.map(|c| c.domain.clone()),
        email_open: d.email_open,
        mail_enabled: mailer::enabled(s),
        mailboxes_available: s.config.encryption_key.is_some(),
        sla_first_response_minutes: d.sla_first_response_minutes,
        sla_resolution_minutes: d.sla_resolution_minutes,
    }
}

#[utoipa::path(get, operation_id = "getServiceDesk", path = "/lists/{id}/service-desk", tag = "service-desk",
    params(("id" = Uuid, Path)), responses((status = 200, body = DeskSettings), (status = 404)), security(("bearer" = [])))]
async fn get_settings(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<DeskSettings>> {
    list_access(&s.db, user.id, id, Role::Viewer).await?;
    let d = load_desk(&s, id).await?;
    Ok(Json(settings_of(&s, &d).await))
}

#[derive(Deserialize, ToSchema)]
pub struct DeskPatch {
    pub portal_access: Option<String>,
    pub portal_intro: Option<String>,
    /// The local part of the desk's own address; an empty string removes the address.
    pub email_local: Option<String>,
    pub email_open: Option<bool>,
    /// Minutes for the first answer; 0 removes the target.
    pub sla_first_response_minutes: Option<i32>,
    /// Minutes for the resolution; 0 removes the target.
    pub sla_resolution_minutes: Option<i32>,
}

#[utoipa::path(patch, operation_id = "updateServiceDesk", path = "/lists/{id}/service-desk", tag = "service-desk",
    params(("id" = Uuid, Path)), request_body = DeskPatch,
    responses((status = 200, body = DeskSettings), (status = 400), (status = 403), (status = 404), (status = 409)), security(("bearer" = [])))]
async fn update_settings(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<DeskPatch>,
) -> ApiResult<Json<DeskSettings>> {
    list_access(&s.db, user.id, id, Role::Admin).await?;
    load_desk(&s, id).await?;
    if let Some(a) = &b.portal_access {
        if !matches!(a.as_str(), "everyone" | "customers") {
            return Err(bad("portal_access must be everyone or customers"));
        }
    }
    if let Some(i) = &b.portal_intro {
        if i.chars().count() > 2000 {
            return Err(bad("the introduction is too long (2000 characters)"));
        }
    }
    for m in [b.sla_first_response_minutes, b.sla_resolution_minutes]
        .into_iter()
        .flatten()
    {
        if !(0..=525_600).contains(&m) {
            return Err(bad(
                "a service level target is 1 minute to 365 days; 0 removes it",
            ));
        }
    }
    let local = match b.email_local.as_deref().map(str::trim) {
        None => None,
        Some("") => Some(None),
        Some(l) => {
            if s.config.service_desk_mail.is_none() {
                return Err(bad("this instance has no mail domain for service desks"));
            }
            let l = l.to_ascii_lowercase();
            if !desk::valid_local(&l) {
                return Err(bad(
                    "the address may contain letters, digits, '.', '_' and '-' (up to 63)",
                ));
            }
            Some(Some(l))
        }
    };
    let res = sqlx::query(
        "UPDATE service_desks SET
            portal_access = COALESCE($2, portal_access),
            portal_intro = COALESCE($3, portal_intro),
            email_local = CASE WHEN $4 THEN $5 ELSE email_local END,
            email_open = COALESCE($6, email_open),
            sla_first_response_minutes = CASE WHEN $7::int IS NULL THEN sla_first_response_minutes ELSE NULLIF($7, 0) END,
            sla_resolution_minutes = CASE WHEN $8::int IS NULL THEN sla_resolution_minutes ELSE NULLIF($8, 0) END
          WHERE list_id = $1",
    )
    .bind(id)
    .bind(&b.portal_access)
    .bind(b.portal_intro.as_deref().map(str::trim))
    .bind(local.is_some())
    .bind(local.flatten())
    .bind(b.email_open)
    .bind(b.sla_first_response_minutes)
    .bind(b.sla_resolution_minutes)
    .execute(&s.db)
    .await;
    match res {
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
            return Err(ApiError::Conflict); // another desk has that address
        }
        r => r?,
    };
    let d = load_desk(&s, id).await?;
    Ok(Json(settings_of(&s, &d).await))
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct CustomerOut {
    pub user_id: Uuid,
    pub name: String,
    pub email: String,
    pub created_at: DateTime<Utc>,
}

#[utoipa::path(get, operation_id = "listServiceDeskCustomers", path = "/lists/{id}/service-desk/customers", tag = "service-desk",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<CustomerOut>), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn list_customers(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<CustomerOut>>> {
    list_access(&s.db, user.id, id, Role::Admin).await?;
    load_desk(&s, id).await?;
    Ok(Json(
        sqlx::query_as(
            "SELECT u.id AS user_id, u.first_name || ' ' || u.last_name AS name, u.email::text AS email, c.created_at
               FROM service_desk_customers c JOIN users u ON u.id = c.user_id AND u.deleted_at IS NULL
              WHERE c.list_id = $1 ORDER BY u.first_name, u.last_name",
        )
        .bind(id)
        .fetch_all(&s.db)
        .await?,
    ))
}

#[derive(Deserialize, ToSchema)]
pub struct CustomerBody {
    /// The e-mail address of an existing account.
    pub email: String,
}

#[utoipa::path(post, operation_id = "addServiceDeskCustomer", path = "/lists/{id}/service-desk/customers", tag = "service-desk",
    params(("id" = Uuid, Path)), request_body = CustomerBody,
    responses((status = 200, body = CustomerOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn add_customer(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<CustomerBody>,
) -> ApiResult<Json<CustomerOut>> {
    list_access(&s.db, user.id, id, Role::Admin).await?;
    load_desk(&s, id).await?;
    let found: Option<(Uuid,)> = sqlx::query_as(
        "SELECT id FROM users WHERE email = $1 AND deleted_at IS NULL AND service_for IS NULL",
    )
    .bind(b.email.trim())
    .fetch_optional(&s.db)
    .await?;
    let (target,) = found.ok_or_else(|| bad("there is no account with this e-mail address"))?;
    sqlx::query(
        "INSERT INTO service_desk_customers (list_id, user_id, added_by) VALUES ($1,$2,$3) ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(target)
    .bind(user.id)
    .execute(&s.db)
    .await?;
    Ok(Json(
        sqlx::query_as(
            "SELECT u.id AS user_id, u.first_name || ' ' || u.last_name AS name, u.email::text AS email, c.created_at
               FROM service_desk_customers c JOIN users u ON u.id = c.user_id
              WHERE c.list_id = $1 AND c.user_id = $2",
        )
        .bind(id)
        .bind(target)
        .fetch_one(&s.db)
        .await?,
    ))
}

#[utoipa::path(delete, operation_id = "removeServiceDeskCustomer", path = "/lists/{id}/service-desk/customers/{user_id}", tag = "service-desk",
    params(("id" = Uuid, Path), ("user_id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn remove_customer(
    State(s): State<AppState>,
    user: AuthUser,
    Path((id, target)): Path<(Uuid, Uuid)>,
) -> ApiResult<Json<OkOut>> {
    list_access(&s.db, user.id, id, Role::Admin).await?;
    sqlx::query("DELETE FROM service_desk_customers WHERE list_id = $1 AND user_id = $2")
        .bind(id)
        .bind(target)
        .execute(&s.db)
        .await?;
    Ok(Json(OkOut { ok: true }))
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct MailboxOut {
    pub id: Uuid,
    pub address: String,
    pub host: String,
    pub port: i32,
    pub tls: bool,
    pub username: String,
    pub folder: String,
    pub enabled: bool,
    pub last_checked_at: Option<DateTime<Utc>>,
    /// Why the last visit failed; empty when it worked.
    pub last_error: Option<String>,
}

const MAILBOX_COLS: &str = "id, address::text AS address, host, port, tls, username, folder, enabled, last_checked_at, last_error";

#[utoipa::path(get, operation_id = "listServiceDeskMailboxes", path = "/lists/{id}/service-desk/mailboxes", tag = "service-desk",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<MailboxOut>), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn list_mailboxes(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<MailboxOut>>> {
    list_access(&s.db, user.id, id, Role::Admin).await?;
    load_desk(&s, id).await?;
    let sql = format!(
        "SELECT {MAILBOX_COLS} FROM service_desk_mailboxes WHERE list_id = $1 ORDER BY created_at"
    );
    Ok(Json(
        sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(id)
            .fetch_all(&s.db)
            .await?,
    ))
}

#[derive(Deserialize, ToSchema)]
pub struct MailboxBody {
    /// The address customers write to (`support@example.com`).
    pub address: String,
    pub host: String,
    /// Default 993.
    pub port: Option<u16>,
    /// Implicit TLS; default `true`.
    pub tls: Option<bool>,
    pub username: String,
    pub password: String,
    /// Default `INBOX`.
    pub folder: Option<String>,
}

fn valid_host(h: &str) -> bool {
    !h.is_empty()
        && h.len() <= 253
        && h.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']'))
}

/// Connects a mailbox of the customer's own mail server. The settings are tried first; a
/// mailbox that cannot be read is not saved.
#[utoipa::path(post, operation_id = "addServiceDeskMailbox", path = "/lists/{id}/service-desk/mailboxes", tag = "service-desk",
    params(("id" = Uuid, Path)), request_body = MailboxBody,
    responses((status = 200, body = MailboxOut), (status = 400), (status = 403), (status = 404), (status = 409)), security(("bearer" = [])))]
async fn add_mailbox(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<MailboxBody>,
) -> ApiResult<Json<MailboxOut>> {
    list_access(&s.db, user.id, id, Role::Admin).await?;
    load_desk(&s, id).await?;
    let key = s.config.encryption_key.ok_or(ApiError::Unavailable(
        "connecting mailboxes needs WORK_ENCRYPTION_KEY on the server",
    ))?;
    let address = b.address.trim().to_ascii_lowercase();
    if !(3..=254).contains(&address.len())
        || address.split('@').count() != 2
        || address.contains(char::is_whitespace)
    {
        return Err(bad("enter a valid e-mail address"));
    }
    let host = b.host.trim().to_ascii_lowercase();
    if !valid_host(&host) {
        return Err(bad("enter a valid host name"));
    }
    let username = b.username.trim();
    if username.is_empty() || username.len() > 254 {
        return Err(bad("enter the user name of the mailbox"));
    }
    if b.password.is_empty() || b.password.len() > 1000 {
        return Err(bad("enter the password of the mailbox"));
    }
    let folder = b
        .folder
        .as_deref()
        .map(str::trim)
        .filter(|f| !f.is_empty())
        .unwrap_or("INBOX");
    if folder.len() > 200 || folder.chars().any(|c| c.is_control() || c == '"') {
        return Err(bad("invalid folder name"));
    }
    let (port, tls) = (b.port.unwrap_or(993), b.tls.unwrap_or(true));
    if port == 0 {
        return Err(bad("invalid port"));
    }
    mailbox::test(&mailbox::Conn {
        host: &host,
        port,
        tls,
        user: username,
        pass: &b.password,
        folder,
        allow_private: s.config.mailbox_allow_private,
    })
    .await
    .map_err(|e| bad(format!("the mailbox cannot be read: {e}")))?;
    let mid = Uuid::new_v4();
    let sql = format!(
        "INSERT INTO service_desk_mailboxes (id, list_id, address, host, port, tls, username, secret, folder)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9) RETURNING {MAILBOX_COLS}"
    );
    let row = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(mid)
        .bind(id)
        .bind(&address)
        .bind(&host)
        .bind(i32::from(port))
        .bind(tls)
        .bind(username)
        .bind(mailbox::encrypt_password(&key, mid, &b.password))
        .bind(folder)
        .fetch_one(&s.db)
        .await;
    match row {
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => Err(ApiError::Conflict),
        r => Ok(Json(r?)),
    }
}

async fn mailbox_list(s: &AppState, user: &AuthUser, mailbox: Uuid) -> ApiResult<Uuid> {
    let row: Option<(Uuid,)> =
        sqlx::query_as("SELECT list_id FROM service_desk_mailboxes WHERE id = $1")
            .bind(mailbox)
            .fetch_optional(&s.db)
            .await?;
    let (list_id,) = row.ok_or(ApiError::NotFound)?;
    list_access(&s.db, user.id, list_id, Role::Admin).await?;
    Ok(list_id)
}

#[derive(Deserialize, ToSchema)]
pub struct MailboxPatch {
    pub enabled: bool,
}

#[utoipa::path(patch, operation_id = "updateServiceDeskMailbox", path = "/service-desk/mailboxes/{id}", tag = "service-desk",
    params(("id" = Uuid, Path)), request_body = MailboxPatch,
    responses((status = 200, body = MailboxOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn update_mailbox(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<MailboxPatch>,
) -> ApiResult<Json<MailboxOut>> {
    mailbox_list(&s, &user, id).await?;
    let sql = format!(
        "UPDATE service_desk_mailboxes SET enabled = $2, last_error = NULL WHERE id = $1 RETURNING {MAILBOX_COLS}"
    );
    Ok(Json(
        sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(id)
            .bind(b.enabled)
            .fetch_one(&s.db)
            .await?,
    ))
}

#[utoipa::path(delete, operation_id = "deleteServiceDeskMailbox", path = "/service-desk/mailboxes/{id}", tag = "service-desk",
    params(("id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn delete_mailbox(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    mailbox_list(&s, &user, id).await?;
    sqlx::query("DELETE FROM service_desk_mailboxes WHERE id = $1")
        .bind(id)
        .execute(&s.db)
        .await?;
    Ok(Json(OkOut { ok: true }))
}

#[derive(Serialize, ToSchema)]
pub struct RequestOut {
    pub list_id: Uuid,
    /// `portal` or `email`
    pub channel: String,
    pub reporter_id: Option<Uuid>,
    pub reporter_email: String,
    pub reporter_name: String,
    pub created_at: DateTime<Utc>,
    /// The target for the first answer of an agent; `null` when the desk has none.
    pub first_response: Option<SlaGoal>,
    /// The target for the resolution; `null` when the desk has none.
    pub resolution: Option<SlaGoal>,
}

/// One service level target of a request.
#[derive(Serialize, ToSchema)]
pub struct SlaGoal {
    pub target_minutes: i32,
    pub due_at: DateTime<Utc>,
    /// When it was reached (first agent answer, or the last time the request was finished);
    /// `null` while it is open.
    pub met_at: Option<DateTime<Utc>>,
}

/// Who raised an issue of a service desk; `null` for any other issue.
#[utoipa::path(get, operation_id = "getCardServiceRequest", path = "/cards/{id}/service-request", tag = "service-desk",
    params(("id" = Uuid, Path)), responses((status = 200, body = Option<RequestOut>), (status = 404)), security(("bearer" = [])))]
async fn card_request(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Option<RequestOut>>> {
    require_card_role(&s.db, user.id, id, Role::Viewer).await?;
    let Some(r) = request_of(&s, id).await? else {
        return Ok(Json(None));
    };
    let d = load_desk(&s, r.list_id).await?;
    // The first answer is the first public comment an agent wrote; customers' own comments carry
    // the channel they came in by.
    let first: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT min(created_at) FROM card_activities
          WHERE card_id = $1 AND type = 'comment'
            AND content ->> 'public' = 'true' AND content -> 'via' IS NULL",
    )
    .bind(id)
    .fetch_one(&s.db)
    .await?;
    // Resolved: it is in a finished status now, since the last move into one.
    let resolved: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT max(h.changed_at)
           FROM card_lists cl
           JOIN list_stages cur ON cur.id = cl.list_stage_id AND cur.is_completed
           JOIN card_history h ON h.card_id = cl.card_id AND h.list_id = cl.list_id AND h.field = 'status'
           JOIN list_stages ls ON ls.id::text = h.to_value #>> '{}' AND ls.is_completed
          WHERE cl.card_id = $1 AND cl.list_id = $2",
    )
    .bind(id)
    .bind(r.list_id)
    .fetch_one(&s.db)
    .await?;
    let goal = |minutes: Option<i32>, met: Option<DateTime<Utc>>| {
        minutes.map(|m| SlaGoal {
            target_minutes: m,
            due_at: r.created_at + chrono::Duration::minutes(i64::from(m)),
            met_at: met,
        })
    };
    Ok(Json(Some(RequestOut {
        list_id: r.list_id,
        channel: r.channel.clone(),
        reporter_id: r.reporter_id,
        reporter_email: r.reporter_email.clone(),
        reporter_name: r.reporter_name.clone(),
        created_at: r.created_at,
        first_response: goal(d.sla_first_response_minutes, first),
        resolution: goal(d.sla_resolution_minutes, resolved),
    })))
}

// ---- the portal (signed-in users) -------------------------------------------------------------

#[derive(Serialize, ToSchema)]
pub struct PortalDesk {
    pub id: Uuid,
    pub name: String,
    pub intro: String,
    /// `customer` or `agent`.
    pub role: String,
    /// Requests may also be sent to this address.
    pub email_address: Option<String>,
}

async fn portal_desk_of(s: &AppState, d: &Desk, role: PortalRole) -> ApiResult<PortalDesk> {
    Ok(PortalDesk {
        id: d.list_id,
        name: d.name.clone(),
        intro: d.portal_intro.clone(),
        role: role.as_str().to_owned(),
        email_address: desk::reply_address(s, d).await?,
    })
}

/// The desks the caller may raise requests with.
#[utoipa::path(get, operation_id = "listPortalDesks", path = "/portal/desks", tag = "service-desk",
    responses((status = 200, body = Vec<PortalDesk>)), security(("bearer" = [])))]
async fn portal_desks(
    State(s): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<Vec<PortalDesk>>> {
    let mut out = vec![];
    for d in candidate_desks(&s, user.id).await? {
        let role = portal_role(&s, user.id, &d).await?;
        if role != PortalRole::None {
            out.push(portal_desk_of(&s, &d, role).await?);
        }
    }
    Ok(Json(out))
}

/// A desk the caller may use; any other (or no desk at all) is the same 404.
async fn usable_desk(s: &AppState, user: &AuthUser, id: Uuid) -> ApiResult<(Desk, PortalRole)> {
    let d = load_desk(s, id).await?;
    match portal_role(s, user.id, &d).await? {
        PortalRole::None => Err(ApiError::NotFound),
        role => Ok((d, role)),
    }
}

#[utoipa::path(get, operation_id = "getPortalDesk", path = "/portal/desks/{id}", tag = "service-desk",
    params(("id" = Uuid, Path)), responses((status = 200, body = PortalDesk), (status = 404)), security(("bearer" = [])))]
async fn portal_desk(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<PortalDesk>> {
    let (d, role) = usable_desk(&s, &user, id).await?;
    Ok(Json(portal_desk_of(&s, &d, role).await?))
}

#[derive(Serialize, Deserialize, ToSchema)]
pub struct PortalStatus {
    pub name: String,
    pub color: String,
    pub is_completed: bool,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct PortalRequestSummary {
    pub id: Uuid,
    pub key: String,
    pub summary: String,
    pub desk_id: Uuid,
    pub desk_name: String,
    #[sqlx(json)]
    pub status: PortalStatus,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

const SUMMARY_SELECT: &str = "SELECT c.id, w.key_prefix || '-' || c.number AS key,
        COALESCE((SELECT c.data ->> f.slug FROM fields f
                   WHERE f.workspace_id = c.workspace_id AND (f.card_type_id = c.card_type_id OR f.card_type_id IS NULL)
                     AND f.is_title AND f.deleted_at IS NULL LIMIT 1), '') AS summary,
        r.list_id AS desk_id, l.name AS desk_name,
        json_build_object('name', st.name, 'color', st.color, 'is_completed', st.is_completed) AS status,
        c.created_at, c.updated_at
   FROM service_requests r
   JOIN cards c ON c.id = r.card_id AND c.deleted_at IS NULL
   JOIN workspaces w ON w.id = c.workspace_id
   JOIN lists l ON l.id = r.list_id AND l.deleted_at IS NULL
   JOIN card_lists cl ON cl.card_id = c.id AND cl.list_id = r.list_id
   JOIN list_stages st ON st.id = cl.list_stage_id";

/// Is the caller the one who asked? By account, or by a confirmed e-mail address (a request sent
/// by mail before the account existed). Addresses count only where sign-up confirms them.
fn reporter_sql(s: &AppState) -> &'static str {
    if s.config.require_email_verification {
        "(r.reporter_id = $1 OR r.reporter_email = (SELECT email FROM users WHERE id = $1))"
    } else {
        "r.reporter_id = $1"
    }
}

#[derive(Deserialize, ToSchema)]
pub struct PortalRequestBody {
    pub summary: String,
    /// Plain text.
    pub description: Option<String>,
}

#[utoipa::path(post, operation_id = "createPortalRequest", path = "/portal/desks/{id}/requests", tag = "service-desk",
    params(("id" = Uuid, Path)), request_body = PortalRequestBody,
    responses((status = 200, body = PortalRequestSummary), (status = 400), (status = 404)), security(("bearer" = [])))]
async fn portal_create_request(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<PortalRequestBody>,
) -> ApiResult<Json<PortalRequestSummary>> {
    let (d, _) = usable_desk(&s, &user, id).await?;
    if b.summary.trim().is_empty() {
        return Err(bad("enter a summary"));
    }
    if b.summary.chars().count() > desk::MAX_SUMMARY {
        return Err(bad("the summary is too long"));
    }
    let description = b.description.unwrap_or_default();
    if description.chars().count() > desk::MAX_TEXT {
        return Err(bad("the description is too long"));
    }
    let (email, name): (String, String) = sqlx::query_as(
        "SELECT email::text, first_name || ' ' || last_name FROM users WHERE id = $1",
    )
    .bind(user.id)
    .fetch_one(&s.db)
    .await?;
    let card = create_request(
        &s,
        &d,
        NewRequest {
            summary: b.summary,
            description,
            channel: "portal",
            reporter_id: Some(user.id),
            reporter_email: email,
            reporter_name: name,
        },
    )
    .await?;
    let sql = format!("{SUMMARY_SELECT} WHERE c.id = $1");
    Ok(Json(
        sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(card.id)
            .fetch_one(&s.db)
            .await?,
    ))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct RequestsQuery {
    /// Only the requests of this desk.
    pub desk: Option<Uuid>,
}

/// The caller's own requests, newest first, on desks they still have access to.
#[utoipa::path(get, operation_id = "listPortalRequests", path = "/portal/requests", tag = "service-desk",
    params(RequestsQuery), responses((status = 200, body = Vec<PortalRequestSummary>)), security(("bearer" = [])))]
async fn portal_requests(
    State(s): State<AppState>,
    user: AuthUser,
    Query(q): Query<RequestsQuery>,
) -> ApiResult<Json<Vec<PortalRequestSummary>>> {
    let sql = format!(
        "{SUMMARY_SELECT} WHERE {} AND ($2::uuid IS NULL OR r.list_id = $2) ORDER BY c.created_at DESC LIMIT 500",
        reporter_sql(&s)
    );
    let rows: Vec<PortalRequestSummary> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(user.id)
        .bind(q.desk)
        .fetch_all(&s.db)
        .await?;
    // Only desks they may still use: losing the customer role ends access to its requests.
    let mut allowed: std::collections::HashMap<Uuid, bool> = Default::default();
    let mut out = vec![];
    for r in rows {
        let ok = match allowed.get(&r.desk_id) {
            Some(ok) => *ok,
            None => {
                let ok = usable_desk(&s, &user, r.desk_id).await.is_ok();
                allowed.insert(r.desk_id, ok);
                ok
            }
        };
        if ok {
            out.push(r);
        }
    }
    Ok(Json(out))
}

/// id, content, author's account name, when.
type CommentRow = (Uuid, SqlJson<Value>, Option<String>, DateTime<Utc>);

#[derive(Serialize, ToSchema)]
pub struct PortalComment {
    pub id: Uuid,
    pub author: String,
    /// Written by the support team (not by the customer).
    pub from_support: bool,
    /// Markdown.
    pub text: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Serialize, ToSchema)]
pub struct PortalRequest {
    #[serde(flatten)]
    pub request: PortalRequestSummary,
    /// Markdown.
    pub description: String,
    pub reporter_name: String,
    pub reporter_email: String,
    /// The replies meant for the customer, oldest first. Internal notes are never here.
    pub comments: Vec<PortalComment>,
}

/// A request the caller may open in the portal: their own, or any of a desk they are an agent of.
async fn readable_request(
    s: &AppState,
    user: &AuthUser,
    key: &str,
) -> ApiResult<(PortalRequestSummary, Desk, bool)> {
    if !crate::util::is_issue_key(key) {
        return Err(ApiError::NotFound);
    }
    let sql = format!("{SUMMARY_SELECT} WHERE w.key_prefix || '-' || c.number = $1");
    let found: Option<PortalRequestSummary> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(key.to_ascii_uppercase())
        .fetch_optional(&s.db)
        .await?;
    let req = found.ok_or(ApiError::NotFound)?;
    let (d, role) = usable_desk(s, user, req.desk_id).await?;
    let sql = format!(
        "SELECT EXISTS (SELECT 1 FROM service_requests r WHERE r.card_id = $2 AND {})",
        reporter_sql(s)
    );
    let (mine,): (bool,) = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(user.id)
        .bind(req.id)
        .fetch_one(&s.db)
        .await?;
    if !mine && role != PortalRole::Agent {
        return Err(ApiError::NotFound);
    }
    Ok((req, d, mine))
}

#[utoipa::path(get, operation_id = "getPortalRequest", path = "/portal/requests/{key}", tag = "service-desk",
    params(("key" = String, Path)), responses((status = 200, body = PortalRequest), (status = 404)), security(("bearer" = [])))]
async fn portal_request(
    State(s): State<AppState>,
    user: AuthUser,
    Path(key): Path<String>,
) -> ApiResult<Json<PortalRequest>> {
    let (req, _, _) = readable_request(&s, &user, &key).await?;
    let (description, reporter_name, reporter_email): (Option<Value>, String, String) =
        sqlx::query_as(
            "SELECT (SELECT c.data -> f.slug FROM fields f
                      WHERE f.workspace_id = c.workspace_id AND (f.card_type_id = c.card_type_id OR f.card_type_id IS NULL)
                        AND f.is_description AND f.deleted_at IS NULL LIMIT 1),
                    r.reporter_name, r.reporter_email::text
               FROM cards c JOIN service_requests r ON r.card_id = c.id WHERE c.id = $1",
        )
        .bind(req.id)
        .fetch_one(&s.db)
        .await?;
    // Public replies only: an agent's reply to the customer, or the customer's own words.
    let rows: Vec<CommentRow> = sqlx::query_as(
        "SELECT a.id, a.content, u.first_name || ' ' || u.last_name, a.created_at
           FROM card_activities a LEFT JOIN users u ON u.id = a.created_by
          WHERE a.card_id = $1 AND a.type = 'comment' AND (a.content ->> 'public') = 'true'
          ORDER BY a.created_at LIMIT 1000",
    )
    .bind(req.id)
    .fetch_all(&s.db)
    .await?;
    let comments = rows
        .into_iter()
        .map(|(id, SqlJson(content), user_name, created_at)| {
            let customer = content.get("via").is_some();
            let author = content
                .pointer("/author/name")
                .and_then(Value::as_str)
                .filter(|n| !n.is_empty())
                .map(str::to_owned)
                .or(user_name)
                .unwrap_or_else(|| "Support".into());
            PortalComment {
                id,
                author,
                from_support: !customer,
                text: content
                    .get("content")
                    .map(rich::to_markdown)
                    .unwrap_or_default(),
                created_at,
            }
        })
        .collect();
    Ok(Json(PortalRequest {
        request: req,
        description: description
            .as_ref()
            .map(rich::to_markdown)
            .unwrap_or_default(),
        reporter_name,
        reporter_email,
        comments,
    }))
}

#[derive(Deserialize, ToSchema)]
pub struct PortalCommentBody {
    /// Plain text.
    pub text: String,
}

#[utoipa::path(post, operation_id = "commentPortalRequest", path = "/portal/requests/{key}/comments", tag = "service-desk",
    params(("key" = String, Path)), request_body = PortalCommentBody,
    responses((status = 200, body = OkOut), (status = 400), (status = 404)), security(("bearer" = [])))]
async fn portal_comment(
    State(s): State<AppState>,
    user: AuthUser,
    Path(key): Path<String>,
    Json(b): Json<PortalCommentBody>,
) -> ApiResult<Json<OkOut>> {
    let (req, d, mine) = readable_request(&s, &user, &key).await?;
    if b.text.chars().count() > desk::MAX_TEXT {
        return Err(bad("the comment is too long"));
    }
    // An agent answering in the portal replies as support, which reaches the reporter.
    if !mine {
        desk::inbound::agent_reply(&s, &d, req.id, user.id, &b.text).await?;
        return Ok(Json(OkOut { ok: true }));
    }
    let (email, name): (String, String) = sqlx::query_as(
        "SELECT email::text, first_name || ' ' || last_name FROM users WHERE id = $1",
    )
    .bind(user.id)
    .fetch_one(&s.db)
    .await?;
    add_customer_comment(
        &s,
        d.workspace_id,
        req.id,
        Some(user.id),
        &name,
        &email,
        &b.text,
        "portal",
    )
    .await?;
    Ok(Json(OkOut { ok: true }))
}
