//! The instance administration: what the instance looks like (branding), and an overview of
//! everything that lives on it. Only accounts flagged `is_instance_admin` get in, and only with a
//! real session (never with an API token). Every change an admin makes is written to an audit log.
//!
//! Admins see accounts, projects and counts; they do not read project content (cards, comments,
//! files) through these endpoints, and no endpoint here returns a secret.

use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{header, HeaderValue},
    response::{IntoResponse, Response},
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use utoipa::ToSchema;
use utoipa_axum::{
    router::{OpenApiRouter, UtoipaMethodRouterExt},
    routes,
};
use uuid::Uuid;

use super::OkOut;
use crate::{
    error::{ApiError, ApiResult},
    security::auth::AuthUser,
    state::AppState,
};

const MAX_FAVICON: usize = 256 * 1024;

/// When this server process started, for the uptime on the system page.
static STARTED: std::sync::LazyLock<DateTime<Utc>> = std::sync::LazyLock::new(Utc::now);

pub fn router() -> OpenApiRouter<AppState> {
    std::sync::LazyLock::force(&STARTED);
    OpenApiRouter::new()
        .routes(routes!(insights))
        .routes(routes!(system))
        .routes(routes!(user_detail))
        .routes(routes!(end_sessions))
        .routes(routes!(erase_user))
        .routes(routes!(get_branding))
        .routes(routes!(get_favicon))
        .routes(routes!(update_branding))
        .routes(routes!(put_favicon).layer(DefaultBodyLimit::max(MAX_FAVICON + 1024)))
        .routes(routes!(delete_favicon))
        .routes(routes!(overview))
        .routes(routes!(list_users))
        .routes(routes!(update_user))
        .routes(routes!(list_projects))
        .routes(routes!(audit_log))
        .routes(routes!(get_policy, update_policy))
}

/// Admin rights are read from the database on every call, never from the token.
pub(crate) async fn require_admin(s: &AppState, user: &AuthUser) -> ApiResult<()> {
    user.require_session()?;
    let ok: Option<(bool,)> = sqlx::query_as("SELECT is_instance_admin FROM users WHERE id = $1 AND deleted_at IS NULL AND disabled_at IS NULL")
        .bind(user.id)
        .fetch_optional(&s.db)
        .await?;
    match ok {
        Some((true,)) => Ok(()),
        _ => Err(ApiError::NotFound), // the admin area does not announce itself
    }
}

pub(crate) async fn audit(
    s: &AppState,
    actor: Uuid,
    action: &str,
    target: Option<String>,
    detail: Value,
) -> ApiResult<()> {
    sqlx::query("INSERT INTO admin_audit (actor, action, target, detail) VALUES ($1,$2,$3,$4)")
        .bind(actor)
        .bind(action)
        .bind(target)
        .bind(detail)
        .execute(&s.db)
        .await?;
    Ok(())
}

// ---- branding ---------------------------------------------------------------------------------

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Branding {
    pub title: String,
    pub description: String,
    /// `#RRGGBB`; the interface derives its accent colour from it.
    pub accent: String,
    pub has_favicon: bool,
    /// Changes whenever the branding does, so caches can be bypassed.
    pub version: i64,
}

/// What every visitor sees: the instance's name, description, accent colour and whether it has its
/// own favicon. Public on purpose (the sign-in page needs it).
#[utoipa::path(get, operation_id = "getBranding", path = "/branding", tag = "admin",
    responses((status = 200, body = Branding)))]
async fn get_branding(State(s): State<AppState>) -> ApiResult<Response> {
    let row: Branding = sqlx::query_as(
        "SELECT title, description, accent, favicon IS NOT NULL AS has_favicon, (extract(epoch FROM updated_at) * 1000)::bigint AS version FROM branding",
    )
    .fetch_one(&s.db)
    .await?;
    Ok((
        [(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"))],
        Json(row),
    )
        .into_response())
}

#[utoipa::path(get, operation_id = "getFavicon", path = "/branding/favicon", tag = "admin",
    responses((status = 200, description = "the favicon bytes"), (status = 404)))]
async fn get_favicon(State(s): State<AppState>) -> ApiResult<Response> {
    let row: Option<(Option<Vec<u8>>, Option<String>)> =
        sqlx::query_as("SELECT favicon, favicon_type FROM branding")
            .fetch_optional(&s.db)
            .await?;
    let (Some(bytes), Some(ty)) = row.map(|r| (r.0, r.1)).unwrap_or((None, None)) else {
        return Err(ApiError::NotFound);
    };
    let mut resp = Response::new(axum::body::Body::from(bytes));
    let h = resp.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&ty).map_err(|e| ApiError::Internal(Box::new(e)))?,
    );
    // An uploaded SVG is only ever shown as an image; if somebody opens it directly it is sandboxed.
    h.insert(
        "content-security-policy",
        HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'; sandbox"),
    );
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=300"),
    );
    Ok(resp)
}

#[derive(Deserialize, ToSchema)]
pub struct BrandingPatch {
    pub title: Option<String>,
    pub description: Option<String>,
    pub accent: Option<String>,
}

fn valid_accent(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|x| x.is_ascii_hexdigit())
}

#[utoipa::path(patch, operation_id = "updateBranding", path = "/admin/branding", tag = "admin",
    request_body = BrandingPatch, responses((status = 200, body = Branding), (status = 400), (status = 404)), security(("bearer" = [])))]
async fn update_branding(
    State(s): State<AppState>,
    user: AuthUser,
    Json(b): Json<BrandingPatch>,
) -> ApiResult<Json<Branding>> {
    require_admin(&s, &user).await?;
    if let Some(t) = &b.title {
        if t.trim().is_empty() || t.chars().count() > 60 || t.chars().any(char::is_control) {
            return Err(ApiError::BadRequest(
                "the title must be 1-60 characters".into(),
            ));
        }
    }
    if let Some(d) = &b.description {
        if d.chars().count() > 300 || d.chars().any(|c| c.is_control() && c != '\n') {
            return Err(ApiError::BadRequest(
                "the description must be at most 300 characters".into(),
            ));
        }
    }
    if b.accent.as_deref().is_some_and(|a| !valid_accent(a)) {
        return Err(ApiError::BadRequest(
            "the accent colour must look like #0C66E4".into(),
        ));
    }
    sqlx::query("UPDATE branding SET title = COALESCE($1,title), description = COALESCE($2,description), accent = COALESCE($3,accent), updated_at = now(), updated_by = $4")
        .bind(b.title.as_deref().map(str::trim))
        .bind(b.description.as_deref().map(str::trim))
        .bind(b.accent.as_deref().map(str::to_uppercase))
        .bind(user.id)
        .execute(&s.db)
        .await?;
    audit(
        &s,
        user.id,
        "branding.update",
        None,
        json!({"title": b.title, "description": b.description, "accent": b.accent}),
    )
    .await?;
    let row = sqlx::query_as("SELECT title, description, accent, favicon IS NOT NULL AS has_favicon, (extract(epoch FROM updated_at) * 1000)::bigint AS version FROM branding")
        .fetch_one(&s.db)
        .await?;
    Ok(Json(row))
}

/// What an uploaded favicon really is, from its bytes. SVG is accepted only without anything active.
pub fn favicon_type(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some("image/png");
    }
    if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("image/jpeg");
    }
    if b.len() > 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    if b.len() > 6 && b[..4] == [0, 0, 1, 0] && u16::from_le_bytes([b[4], b[5]]) > 0 {
        return Some("image/x-icon");
    }
    let text = std::str::from_utf8(b).ok()?;
    let lower = text.to_ascii_lowercase();
    let head = lower.trim_start();
    if !(head.starts_with("<svg") || head.starts_with("<?xml")) || !lower.contains("<svg") {
        return None;
    }
    // Nothing that runs, loads, or embeds: scripts, handlers, foreign content, external references.
    let forbidden = [
        "<script",
        "<foreignobject",
        "<!entity",
        "<!doctype",
        "javascript:",
        "data:text",
        "<iframe",
        "<object",
        "<embed",
        "<use",
        "<image",
        "xlink:href=\"http",
        "href=\"http",
        "href='http",
        "@import",
        "url(http",
    ];
    if forbidden.iter().any(|f| lower.contains(f)) || has_event_handler(&lower) {
        return None;
    }
    Some("image/svg+xml")
}

fn has_event_handler(lower: &str) -> bool {
    // Any attribute that starts with "on" followed by letters and `=`: `onload=`, `onclick =`.
    // An attribute name may follow any whitespace or a `/` (`<rect/onload=...>`), not only a space.
    let bytes = lower.as_bytes();
    let mut i = 0;
    while let Some(pos) = lower[i..].find("on") {
        let at = i + pos;
        let start = at + 2;
        i = start;
        let after_separator = at > 0
            && (bytes[at - 1].is_ascii_whitespace()
                || matches!(bytes[at - 1], b'/' | b'"' | b'\''));
        if !after_separator {
            continue;
        }
        let rest = &bytes[start..];
        let letters = rest.iter().take_while(|c| c.is_ascii_alphabetic()).count();
        if letters > 0 && rest[letters..].iter().find(|c| !c.is_ascii_whitespace()) == Some(&b'=') {
            return true;
        }
    }
    false
}

#[utoipa::path(put, operation_id = "putFavicon", path = "/admin/branding/favicon", tag = "admin",
    request_body(content = String, content_type = "application/octet-stream", description = "PNG, JPEG, WebP, ICO or a plain SVG, at most 256 KB"),
    responses((status = 200, body = Branding), (status = 400), (status = 404)), security(("bearer" = [])))]
async fn put_favicon(
    State(s): State<AppState>,
    user: AuthUser,
    body: Bytes,
) -> ApiResult<Json<Branding>> {
    require_admin(&s, &user).await?;
    if body.is_empty() || body.len() > MAX_FAVICON {
        return Err(ApiError::BadRequest(
            "the favicon must be between 1 byte and 256 KB".into(),
        ));
    }
    let ty = favicon_type(&body)
        .ok_or_else(|| ApiError::BadRequest("use a PNG, JPEG, WebP, ICO or a plain SVG".into()))?;
    sqlx::query(
        "UPDATE branding SET favicon = $1, favicon_type = $2, updated_at = now(), updated_by = $3",
    )
    .bind(body.to_vec())
    .bind(ty)
    .bind(user.id)
    .execute(&s.db)
    .await?;
    audit(
        &s,
        user.id,
        "branding.favicon",
        None,
        json!({"type": ty, "bytes": body.len()}),
    )
    .await?;
    let row = sqlx::query_as("SELECT title, description, accent, favicon IS NOT NULL AS has_favicon, (extract(epoch FROM updated_at) * 1000)::bigint AS version FROM branding")
        .fetch_one(&s.db)
        .await?;
    Ok(Json(row))
}

#[utoipa::path(delete, operation_id = "deleteFavicon", path = "/admin/branding/favicon", tag = "admin",
    responses((status = 200, body = Branding), (status = 404)), security(("bearer" = [])))]
async fn delete_favicon(State(s): State<AppState>, user: AuthUser) -> ApiResult<Json<Branding>> {
    require_admin(&s, &user).await?;
    sqlx::query("UPDATE branding SET favicon = NULL, favicon_type = NULL, updated_at = now(), updated_by = $1")
        .bind(user.id)
        .execute(&s.db)
        .await?;
    audit(&s, user.id, "branding.favicon.reset", None, json!({})).await?;
    let row = sqlx::query_as("SELECT title, description, accent, favicon IS NOT NULL AS has_favicon, (extract(epoch FROM updated_at) * 1000)::bigint AS version FROM branding")
        .fetch_one(&s.db)
        .await?;
    Ok(Json(row))
}

// ---- overview -----------------------------------------------------------------------------------

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Counts {
    pub users: i64,
    pub users_disabled: i64,
    pub admins: i64,
    pub users_with_mfa: i64,
    pub users_with_passkeys: i64,
    pub projects: i64,
    pub workspaces: i64,
    pub lists: i64,
    pub cards: i64,
    pub comments: i64,
    pub files: i64,
    pub file_bytes: i64,
    pub automations_enabled: i64,
    pub active_sessions: i64,
    pub api_tokens: i64,
}

#[derive(Serialize, ToSchema)]
pub struct ConfigSummary {
    pub version: String,
    pub registration_enabled: bool,
    pub email_enabled: bool,
    pub email_verification_required: bool,
    pub sso_providers: Vec<String>,
    pub mfa_available: bool,
    pub storage: String,
    pub scheduler: bool,
    pub shared_rate_limit: bool,
}

#[derive(Serialize, ToSchema)]
pub struct Overview {
    pub counts: Counts,
    /// Settings that matter for running the instance. Never contains a secret.
    pub config: ConfigSummary,
}

#[utoipa::path(get, operation_id = "adminOverview", path = "/admin/overview", tag = "admin",
    responses((status = 200, body = Overview), (status = 404)), security(("bearer" = [])))]
async fn overview(State(s): State<AppState>, user: AuthUser) -> ApiResult<Json<Overview>> {
    require_admin(&s, &user).await?;
    let counts: Counts = sqlx::query_as(
        "SELECT
           (SELECT count(*) FROM users WHERE deleted_at IS NULL) AS users,
           (SELECT count(*) FROM users WHERE deleted_at IS NULL AND disabled_at IS NOT NULL) AS users_disabled,
           (SELECT count(*) FROM users WHERE deleted_at IS NULL AND is_instance_admin) AS admins,
           (SELECT count(*) FROM users WHERE deleted_at IS NULL AND mfa_enabled_at IS NOT NULL) AS users_with_mfa,
           (SELECT count(DISTINCT user_id) FROM passkeys) AS users_with_passkeys,
           (SELECT count(*) FROM projects) AS projects,
           (SELECT count(*) FROM workspaces) AS workspaces,
           (SELECT count(*) FROM lists WHERE deleted_at IS NULL) AS lists,
           (SELECT count(*) FROM cards WHERE deleted_at IS NULL) AS cards,
           (SELECT count(*) FROM card_activities WHERE type = 'comment') AS comments,
           (SELECT count(*) FROM files) AS files,
           (SELECT COALESCE(sum(size), 0)::bigint FROM files) AS file_bytes,
           (SELECT count(*) FROM automations WHERE is_enabled AND deleted_at IS NULL) AS automations_enabled,
           (SELECT count(*) FROM sessions WHERE revoked_at IS NULL AND rotated_at IS NULL AND expires_at > now()) AS active_sessions,
           (SELECT count(*) FROM api_tokens WHERE revoked_at IS NULL AND (expires_at IS NULL OR expires_at > now())) AS api_tokens",
    )
    .fetch_one(&s.db)
    .await?;
    let c = &s.config;
    let registration_enabled = registration_open(&s).await?;
    Ok(Json(Overview {
        counts,
        config: ConfigSummary {
            version: s.config.version.clone(),
            registration_enabled,
            email_enabled: c.smtp.is_some(),
            email_verification_required: c.require_email_verification,
            sso_providers: c.sso.names(),
            mfa_available: c.encryption_key.is_some(),
            storage: match c.storage {
                crate::config::StorageConfig::Local => "local",
                crate::config::StorageConfig::S3(_) => "s3",
                crate::config::StorageConfig::Azure(_) => "azure",
            }
            .into(),
            scheduler: c.scheduler,
            shared_rate_limit: c.shared_rate_limit,
        },
    }))
}

// ---- users ------------------------------------------------------------------------------------

#[derive(Deserialize)]
struct UserQuery {
    query: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct AdminUser {
    pub id: Uuid,
    pub email: String,
    pub first_name: String,
    pub last_name: String,
    pub created_at: DateTime<Utc>,
    pub is_instance_admin: bool,
    /// Was given the right to start workspaces (counts when the policy is `granted`).
    pub can_create_workspaces: bool,
    pub disabled: bool,
    pub locked: bool,
    pub mfa_enabled: bool,
    pub passkeys: i64,
    pub has_password: bool,
    pub sso: Vec<String>,
    pub projects: i64,
    pub last_active_at: Option<DateTime<Utc>>,
}

#[derive(Serialize, ToSchema)]
pub struct UserPage {
    pub total: i64,
    pub users: Vec<AdminUser>,
}

#[utoipa::path(get, operation_id = "adminListUsers", path = "/admin/users", tag = "admin",
    params(("query" = Option<String>, Query), ("limit" = Option<i64>, Query), ("offset" = Option<i64>, Query)),
    responses((status = 200, body = UserPage), (status = 404)), security(("bearer" = [])))]
async fn list_users(
    State(s): State<AppState>,
    user: AuthUser,
    Query(q): Query<UserQuery>,
) -> ApiResult<Json<UserPage>> {
    require_admin(&s, &user).await?;
    let pattern = q
        .query
        .as_deref()
        .map(|t| {
            t.trim()
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        })
        .filter(|t| !t.is_empty() && t.chars().count() <= 100)
        .map(|t| format!("%{t}%"));
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let offset = q.offset.unwrap_or(0).max(0);
    let filter = "u.deleted_at IS NULL AND ($1::text IS NULL OR u.email::text ILIKE $1 ESCAPE '\\' OR (u.first_name || ' ' || u.last_name) ILIKE $1 ESCAPE '\\')";
    let (total,): (i64,) = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT count(*) FROM users u WHERE {filter}"
    )))
    .bind(&pattern)
    .fetch_one(&s.db)
    .await?;
    let users = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT u.id, u.email::text AS email, u.first_name, u.last_name, u.created_at, u.is_instance_admin, u.can_create_workspaces,
                u.disabled_at IS NOT NULL AS disabled, EXISTS (SELECT 1 FROM login_locks l WHERE l.user_id = u.id AND l.locked_until > now()) AS locked,
                u.mfa_enabled_at IS NOT NULL AS mfa_enabled,
                (SELECT count(*) FROM passkeys p WHERE p.user_id = u.id) AS passkeys,
                u.password_hash <> '' AS has_password,
                COALESCE((SELECT array_agg(i.provider ORDER BY i.provider) FROM sso_identities i WHERE i.user_id = u.id), '{{}}') AS sso,
                (SELECT count(*) FROM project_members m WHERE m.user_id = u.id) AS projects,
                (SELECT max(created_at) FROM sessions x WHERE x.user_id = u.id) AS last_active_at
           FROM users u WHERE {filter} ORDER BY u.created_at, u.id LIMIT $2 OFFSET $3"
    )))
    .bind(&pattern)
    .bind(limit)
    .bind(offset)
    .fetch_all(&s.db)
    .await?;
    Ok(Json(UserPage { total, users }))
}

#[derive(Deserialize, ToSchema)]
pub struct UserPatch {
    pub is_instance_admin: Option<bool>,
    /// Blocks sign-in everywhere (sessions end at once) or lifts the block.
    pub disabled: Option<bool>,
    /// Clears a lock-out after failed sign-ins.
    pub unlock: Option<bool>,
    /// Gives or takes the right to start workspaces.
    pub can_create_workspaces: Option<bool>,
}

#[utoipa::path(patch, operation_id = "adminUpdateUser", path = "/admin/users/{id}", tag = "admin",
    params(("id" = Uuid, Path)), request_body = UserPatch,
    responses((status = 200, body = OkOut), (status = 404), (status = 409)), security(("bearer" = [])))]
async fn update_user(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<UserPatch>,
) -> ApiResult<Json<OkOut>> {
    require_admin(&s, &user).await?;
    // Nobody locks themselves out of the admin area, and the instance always keeps an administrator.
    if id == user.id && (b.disabled == Some(true) || b.is_instance_admin == Some(false)) {
        return Err(ApiError::Conflict);
    }
    let mut tx = s.db.begin().await?;
    crate::security::authz::lock_instance_admins(&mut tx).await?;
    let exists: Option<(bool, Option<Uuid>)> = sqlx::query_as(
        "SELECT is_instance_admin, service_for FROM users WHERE id = $1 AND deleted_at IS NULL FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let (was_admin, service) = exists.ok_or(ApiError::NotFound)?;
    // The account an app acts with is not a person: it is neither promoted nor switched on or off by hand.
    if service.is_some() {
        return Err(ApiError::Conflict);
    }
    if was_admin && (b.is_instance_admin == Some(false) || b.disabled == Some(true)) {
        let (others,): (i64,) = sqlx::query_as("SELECT count(*) FROM users WHERE is_instance_admin AND disabled_at IS NULL AND deleted_at IS NULL AND id <> $1")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
        if others == 0 {
            return Err(ApiError::Conflict);
        }
    }
    if let Some(a) = b.is_instance_admin {
        sqlx::query("UPDATE users SET is_instance_admin = $2 WHERE id = $1")
            .bind(id)
            .bind(a)
            .execute(&mut *tx)
            .await?;
    }
    match b.disabled {
        Some(true) => {
            sqlx::query(
                "UPDATE users SET disabled_at = now() WHERE id = $1 AND disabled_at IS NULL",
            )
            .bind(id)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "UPDATE sessions SET revoked_at = now() WHERE user_id = $1 AND revoked_at IS NULL",
            )
            .bind(id)
            .execute(&mut *tx)
            .await?;
        }
        Some(false) => {
            sqlx::query("UPDATE users SET disabled_at = NULL WHERE id = $1")
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        None => {}
    }
    if let Some(c) = b.can_create_workspaces {
        sqlx::query("UPDATE users SET can_create_workspaces = $2 WHERE id = $1")
            .bind(id)
            .bind(c)
            .execute(&mut *tx)
            .await?;
    }
    if b.unlock == Some(true) {
        sqlx::query("DELETE FROM login_locks WHERE user_id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    audit(&s, user.id, "user.update", Some(id.to_string()), json!({"is_instance_admin": b.is_instance_admin, "disabled": b.disabled, "unlock": b.unlock, "can_create_workspaces": b.can_create_workspaces})).await?;
    Ok(Json(OkOut { ok: true }))
}

// ---- insights and system ----------------------------------------------------------------------

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct DayCounts {
    /// The day (UTC), `YYYY-MM-DD`.
    pub day: String,
    pub signups: i64,
    /// People who signed in or refreshed a session that day.
    pub active_users: i64,
    pub issues_created: i64,
    pub comments: i64,
    pub page_edits: i64,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct BusyWorkspace {
    pub id: Uuid,
    pub name: String,
    pub key_prefix: String,
    pub members: i64,
    pub issues: i64,
    /// Issues created in the last 30 days.
    pub issues_recent: i64,
}

#[derive(Serialize, ToSchema)]
pub struct Insights {
    /// The last 30 days, oldest first, every day present.
    pub days: Vec<DayCounts>,
    pub active_7d: i64,
    pub active_30d: i64,
    pub workspaces: Vec<BusyWorkspace>,
}

/// What happens on the instance: activity per day over 30 days and the busiest workspaces.
#[utoipa::path(get, operation_id = "adminInsights", path = "/admin/insights", tag = "admin",
    responses((status = 200, body = Insights), (status = 404)), security(("bearer" = [])))]
async fn insights(State(s): State<AppState>, user: AuthUser) -> ApiResult<Json<Insights>> {
    require_admin(&s, &user).await?;
    let days: Vec<DayCounts> = sqlx::query_as(
        "WITH d AS (SELECT generate_series((now() AT TIME ZONE 'utc')::date - 29, (now() AT TIME ZONE 'utc')::date, '1 day')::date AS day)
         SELECT to_char(d.day, 'YYYY-MM-DD') AS day,
                (SELECT count(*) FROM users u WHERE (u.created_at AT TIME ZONE 'utc')::date = d.day) AS signups,
                (SELECT count(DISTINCT x.user_id) FROM sessions x WHERE (x.created_at AT TIME ZONE 'utc')::date = d.day) AS active_users,
                (SELECT count(*) FROM cards c WHERE (c.created_at AT TIME ZONE 'utc')::date = d.day) AS issues_created,
                (SELECT count(*) FROM card_activities a WHERE a.type = 'comment' AND (a.created_at AT TIME ZONE 'utc')::date = d.day)
                  + (SELECT count(*) FROM page_comments pc WHERE (pc.created_at AT TIME ZONE 'utc')::date = d.day) AS comments,
                (SELECT count(*) FROM page_versions v WHERE (v.created_at AT TIME ZONE 'utc')::date = d.day) AS page_edits
           FROM d ORDER BY d.day",
    )
    .fetch_all(&s.db)
    .await?;
    let (active_7d, active_30d): (i64, i64) = sqlx::query_as(
        "SELECT count(DISTINCT user_id) FILTER (WHERE created_at > now() - interval '7 days'),
                count(DISTINCT user_id) FILTER (WHERE created_at > now() - interval '30 days')
           FROM sessions",
    )
    .fetch_one(&s.db)
    .await?;
    let workspaces = sqlx::query_as(
        "SELECT w.id, w.name, w.key_prefix,
                (SELECT count(*) FROM project_members m WHERE m.project_id = w.project_id) AS members,
                (SELECT count(*) FROM cards c WHERE c.workspace_id = w.id AND c.deleted_at IS NULL) AS issues,
                (SELECT count(*) FROM cards c WHERE c.workspace_id = w.id AND c.created_at > now() - interval '30 days') AS issues_recent
           FROM workspaces w
          ORDER BY issues_recent DESC, issues DESC, w.name
          LIMIT 6",
    )
    .fetch_all(&s.db)
    .await?;
    Ok(Json(Insights {
        days,
        active_7d,
        active_30d,
        workspaces,
    }))
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct MigrationRun {
    pub version: i64,
    pub description: String,
    pub installed_on: DateTime<Utc>,
    pub success: bool,
    /// How long it took, in milliseconds.
    pub millis: i64,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct DataMigrationRun {
    pub name: String,
    pub done_at: DateTime<Utc>,
}

#[derive(Serialize, ToSchema)]
pub struct DeploymentInfo {
    pub version: String,
    pub started_at: DateTime<Utc>,
    pub database_version: String,
    pub database_bytes: i64,
    pub database_connections: i64,
    /// The newest schema migrations, newest first.
    pub migrations: Vec<MigrationRun>,
    pub migrations_total: i64,
    pub data_migrations: Vec<DataMigrationRun>,
    pub email_enabled: bool,
    pub storage: String,
    /// New files are stored encrypted (`WORK_ENCRYPTION_KEY` is set).
    pub files_encrypted: bool,
    pub scheduler: bool,
    pub shared_rate_limit: bool,
    pub mfa_available: bool,
    pub sso_providers: Vec<String>,
    pub ai_enabled: bool,
    pub registration_enabled: bool,
}

/// The running deployment: version, uptime, database, migrations and which services are set up.
#[utoipa::path(get, operation_id = "adminSystem", path = "/admin/system", tag = "admin",
    responses((status = 200, body = DeploymentInfo), (status = 404)), security(("bearer" = [])))]
async fn system(State(s): State<AppState>, user: AuthUser) -> ApiResult<Json<DeploymentInfo>> {
    require_admin(&s, &user).await?;
    let (database_version, database_bytes, database_connections): (String, i64, i64) =
        sqlx::query_as(
            "SELECT current_setting('server_version'), pg_database_size(current_database()),
                (SELECT count(*) FROM pg_stat_activity WHERE datname = current_database())",
        )
        .fetch_one(&s.db)
        .await?;
    let migrations = sqlx::query_as(
        "SELECT version, description, installed_on, success, (execution_time / 1000000)::bigint AS millis
           FROM _sqlx_migrations ORDER BY version DESC LIMIT 8",
    )
    .fetch_all(&s.db)
    .await?;
    let (migrations_total,): (i64,) = sqlx::query_as("SELECT count(*) FROM _sqlx_migrations")
        .fetch_one(&s.db)
        .await?;
    let data_migrations =
        sqlx::query_as("SELECT name, done_at FROM data_migrations ORDER BY done_at DESC LIMIT 8")
            .fetch_all(&s.db)
            .await?;
    let c = &s.config;
    Ok(Json(DeploymentInfo {
        version: c.version.clone(),
        started_at: *STARTED,
        database_version,
        database_bytes,
        database_connections,
        migrations,
        migrations_total,
        data_migrations,
        email_enabled: c.smtp.is_some(),
        storage: match c.storage {
            crate::config::StorageConfig::Local => "local",
            crate::config::StorageConfig::S3(_) => "s3",
            crate::config::StorageConfig::Azure(_) => "azure",
        }
        .into(),
        files_encrypted: s.storage.encrypted(),
        scheduler: c.scheduler,
        shared_rate_limit: c.shared_rate_limit,
        mfa_available: c.encryption_key.is_some(),
        sso_providers: c.sso.names(),
        ai_enabled: s.ai().await.is_some(),
        registration_enabled: registration_open(&s).await?,
    }))
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct UserMembership {
    pub project_id: Uuid,
    pub project_name: String,
    pub role: String,
    /// Sees only what was shared with them.
    pub restricted: bool,
    pub workspaces: Vec<String>,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct UserSession {
    pub id: Uuid,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub user_agent: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct AdminUserDetail {
    pub memberships: Vec<UserMembership>,
    pub sessions: Vec<UserSession>,
    pub api_tokens: i64,
    pub issues_created: i64,
    pub comments: i64,
    pub page_edits: i64,
}

/// One person: where they are a member, their open sessions and what they have done.
#[utoipa::path(get, operation_id = "adminUserDetail", path = "/admin/users/{id}", tag = "admin",
    params(("id" = Uuid, Path)), responses((status = 200, body = AdminUserDetail), (status = 404)), security(("bearer" = [])))]
async fn user_detail(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<AdminUserDetail>> {
    require_admin(&s, &user).await?;
    let memberships = sqlx::query_as(
        "SELECT p.id AS project_id, p.name AS project_name, m.role, m.restricted,
                COALESCE((SELECT array_agg(w.name ORDER BY w.name) FROM workspaces w WHERE w.project_id = p.id), '{}') AS workspaces
           FROM project_members m JOIN projects p ON p.id = m.project_id
          WHERE m.user_id = $1 ORDER BY p.name",
    )
    .bind(id)
    .fetch_all(&s.db)
    .await?;
    let sessions = sqlx::query_as(
        "SELECT id, created_at, expires_at, user_agent FROM sessions
          WHERE user_id = $1 AND revoked_at IS NULL AND rotated_at IS NULL AND expires_at > now()
          ORDER BY created_at DESC LIMIT 20",
    )
    .bind(id)
    .fetch_all(&s.db)
    .await?;
    let (api_tokens, issues_created, comments, page_edits): (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM api_tokens t WHERE t.user_id = $1 AND t.revoked_at IS NULL),
                (SELECT count(*) FROM cards c WHERE c.created_by = $1),
                (SELECT count(*) FROM card_activities a WHERE a.created_by = $1 AND a.type = 'comment'),
                (SELECT count(*) FROM page_versions v WHERE v.author_id = $1)",
    )
    .bind(id)
    .fetch_one(&s.db)
    .await?;
    Ok(Json(AdminUserDetail {
        memberships,
        sessions,
        api_tokens,
        issues_created,
        comments,
        page_edits,
    }))
}

/// Signs a person out everywhere: every open session ends at once.
#[utoipa::path(delete, operation_id = "adminEndSessions", path = "/admin/users/{id}/sessions", tag = "admin",
    params(("id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 404)), security(("bearer" = [])))]
async fn end_sessions(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    require_admin(&s, &user).await?;
    sqlx::query("UPDATE sessions SET revoked_at = now() WHERE user_id = $1 AND revoked_at IS NULL")
        .bind(id)
        .execute(&s.db)
        .await?;
    audit(
        &s,
        user.id,
        "user.sessions_end",
        Some(id.to_string()),
        json!({}),
    )
    .await?;
    Ok(Json(OkOut { ok: true }))
}

/// Erases a person's account (GDPR Art. 17), as they could themselves: sign-in methods, sessions,
/// tokens, notifications and private lists go; what they wrote in shared projects stays under
/// "Deleted user". Refused (409) for one's own account (use the account settings), for the last
/// administrator, and while they are the only owner of a project others still use.
#[utoipa::path(delete, operation_id = "adminEraseUser", path = "/admin/users/{id}", tag = "admin",
    params(("id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 404), (status = 409)), security(("bearer" = [])))]
async fn erase_user(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    require_admin(&s, &user).await?;
    if id == user.id {
        return Err(ApiError::Conflict);
    }
    let exists: Option<(Uuid,)> =
        sqlx::query_as("SELECT id FROM users WHERE id = $1 AND deleted_at IS NULL")
            .bind(id)
            .fetch_optional(&s.db)
            .await?;
    exists.ok_or(ApiError::NotFound)?;
    if crate::domain::privacy::erase(&s, id).await?.is_err() {
        return Err(ApiError::Conflict);
    }
    // The audit keeps that it happened, not who it was.
    audit(&s, user.id, "user.erase", Some(id.to_string()), json!({})).await?;
    Ok(Json(OkOut { ok: true }))
}

// ---- policy -----------------------------------------------------------------------------------

#[derive(Serialize, ToSchema)]
pub struct Policy {
    /// Who may start workspaces: `admins`, `granted` (admins and the people given the right) or
    /// `everyone`.
    pub workspace_creation: String,
    /// What applies when the panel has not set it: the instance's `WORK_WORKSPACE_CREATION`.
    pub workspace_creation_default: String,
    /// The panel has set it.
    pub workspace_creation_set: bool,
    /// Whether new people may sign up (also through single sign-on and invitations confirmed by
    /// e-mail).
    pub registration_enabled: bool,
    /// What applies when the panel has not set it: the instance's `WORK_REGISTRATION_ENABLED`.
    pub registration_enabled_default: bool,
    /// The panel has set it.
    pub registration_enabled_set: bool,
}

async fn read_policy(s: &AppState) -> ApiResult<Policy> {
    let (set, registration): (Option<String>, Option<bool>) =
        sqlx::query_as("SELECT workspace_creation, registration_enabled FROM instance_policy")
            .fetch_one(&s.db)
            .await?;
    Ok(Policy {
        workspace_creation: set
            .clone()
            .unwrap_or_else(|| s.config.workspace_creation.clone()),
        workspace_creation_default: s.config.workspace_creation.clone(),
        workspace_creation_set: set.is_some(),
        registration_enabled: registration.unwrap_or(s.config.registration_enabled),
        registration_enabled_default: s.config.registration_enabled,
        registration_enabled_set: registration.is_some(),
    })
}

/// Whether new people may sign up: the admin panel's choice, else `WORK_REGISTRATION_ENABLED`.
pub(crate) async fn registration_open(s: &AppState) -> Result<bool, sqlx::Error> {
    let row: Option<(Option<bool>,)> =
        sqlx::query_as("SELECT registration_enabled FROM instance_policy")
            .fetch_optional(&s.db)
            .await?;
    Ok(row
        .and_then(|r| r.0)
        .unwrap_or(s.config.registration_enabled))
}

/// A field that may be left out (unchanged), `null` (back to the default) or a value.
fn present<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

#[utoipa::path(get, operation_id = "adminGetPolicy", path = "/admin/policy", tag = "admin",
    responses((status = 200, body = Policy), (status = 404)), security(("bearer" = [])))]
async fn get_policy(State(s): State<AppState>, user: AuthUser) -> ApiResult<Json<Policy>> {
    require_admin(&s, &user).await?;
    read_policy(&s).await.map(Json)
}

#[derive(Deserialize, ToSchema)]
pub struct PolicyPatch {
    /// `admins`, `granted` or `everyone`; `null` goes back to the instance's default, left out
    /// keeps it.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>)]
    pub workspace_creation: Option<Option<String>>,
    /// Whether new people may sign up; `null` goes back to the instance's default, left out
    /// keeps it.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<bool>)]
    pub registration_enabled: Option<Option<bool>>,
}

#[utoipa::path(put, operation_id = "adminUpdatePolicy", path = "/admin/policy", tag = "admin",
    request_body = PolicyPatch, responses((status = 200, body = Policy), (status = 400), (status = 404)),
    security(("bearer" = [])))]
async fn update_policy(
    State(s): State<AppState>,
    user: AuthUser,
    Json(b): Json<PolicyPatch>,
) -> ApiResult<Json<Policy>> {
    require_admin(&s, &user).await?;
    if let Some(Some(m)) = &b.workspace_creation {
        if !matches!(m.as_str(), "admins" | "granted" | "everyone") {
            return Err(ApiError::BadRequest(
                "workspace_creation must be admins, granted or everyone".into(),
            ));
        }
    }
    // Each field changes only when it was sent.
    sqlx::query(
        "UPDATE instance_policy SET
            workspace_creation = CASE WHEN $1 THEN $2 ELSE workspace_creation END,
            registration_enabled = CASE WHEN $3 THEN $4 ELSE registration_enabled END,
            updated_at = now(), updated_by = $5",
    )
    .bind(b.workspace_creation.is_some())
    .bind(b.workspace_creation.clone().flatten())
    .bind(b.registration_enabled.is_some())
    .bind(b.registration_enabled.flatten())
    .bind(user.id)
    .execute(&s.db)
    .await?;
    let mut changed = serde_json::Map::new();
    if let Some(v) = &b.workspace_creation {
        changed.insert("workspace_creation".into(), json!(v));
    }
    if let Some(v) = b.registration_enabled {
        changed.insert("registration_enabled".into(), json!(v));
    }
    audit(&s, user.id, "policy.update", None, Value::Object(changed)).await?;
    read_policy(&s).await.map(Json)
}

// ---- projects and audit ---------------------------------------------------------------------------

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct AdminProject {
    pub id: Uuid,
    pub name: String,
    pub created_at: DateTime<Utc>,
    pub owner_email: Option<String>,
    pub members: i64,
    pub workspaces: i64,
    pub cards: i64,
    pub file_bytes: i64,
}

#[utoipa::path(get, operation_id = "adminListProjects", path = "/admin/projects", tag = "admin",
    responses((status = 200, body = Vec<AdminProject>), (status = 404)), security(("bearer" = [])))]
async fn list_projects(
    State(s): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<Vec<AdminProject>>> {
    require_admin(&s, &user).await?;
    Ok(Json(
        sqlx::query_as(
            "SELECT p.id, p.name, p.created_at,
                    (SELECT u.email::text FROM project_members m JOIN users u ON u.id = m.user_id WHERE m.project_id = p.id AND m.role = 'owner' ORDER BY m.created_at LIMIT 1) AS owner_email,
                    (SELECT count(*) FROM project_members m WHERE m.project_id = p.id) AS members,
                    (SELECT count(*) FROM workspaces w WHERE w.project_id = p.id) AS workspaces,
                    (SELECT count(*) FROM cards c JOIN workspaces w ON w.id = c.workspace_id WHERE w.project_id = p.id AND c.deleted_at IS NULL) AS cards,
                    (SELECT COALESCE(sum(f.size), 0)::bigint FROM files f WHERE f.project_id = p.id) AS file_bytes
               FROM projects p ORDER BY p.created_at LIMIT 500",
        )
        .fetch_all(&s.db)
        .await?,
    ))
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct AuditEntry {
    pub id: i64,
    pub at: DateTime<Utc>,
    pub actor_email: Option<String>,
    pub action: String,
    pub target: Option<String>,
    #[schema(value_type = Object)]
    pub detail: sqlx::types::Json<Value>,
}

#[utoipa::path(get, operation_id = "adminAuditLog", path = "/admin/audit", tag = "admin",
    responses((status = 200, body = Vec<AuditEntry>), (status = 404)), security(("bearer" = [])))]
async fn audit_log(State(s): State<AppState>, user: AuthUser) -> ApiResult<Json<Vec<AuditEntry>>> {
    require_admin(&s, &user).await?;
    Ok(Json(
        sqlx::query_as(
            "SELECT a.id, a.at, u.email::text AS actor_email, a.action, a.target, a.detail
               FROM admin_audit a LEFT JOIN users u ON u.id = a.actor ORDER BY a.at DESC, a.id DESC LIMIT 200",
        )
        .fetch_all(&s.db)
        .await?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_handlers_are_found_after_any_separator() {
        for svg in [
            "<svg><rect onload=x>",
            "<svg><rect\nonload=x>",
            "<svg><rect\tonclick =x>",
            "<svg><rect/onload=x>",
        ] {
            assert!(has_event_handler(svg), "{svg:?}");
        }
        for svg in ["<svg><text>only one</text>", "<svg data-icon=\"x\">"] {
            assert!(!has_event_handler(svg), "{svg:?}");
        }
    }

    #[test]
    fn favicons_are_recognised_by_content() {
        assert_eq!(
            favicon_type(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0]),
            Some("image/png")
        );
        assert_eq!(favicon_type(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
        assert_eq!(
            favicon_type(b"RIFF\x00\x00\x00\x00WEBPVP8 "),
            Some("image/webp")
        );
        assert_eq!(
            favicon_type(&[0, 0, 1, 0, 1, 0, 16, 16]),
            Some("image/x-icon")
        );
        assert_eq!(
            favicon_type(
                b"<svg xmlns=\"http://www.w3.org/2000/svg\"><rect width=\"4\" height=\"4\"/></svg>"
            ),
            Some("image/svg+xml")
        );
        assert_eq!(
            favicon_type(
                b"<?xml version=\"1.0\"?><svg viewBox=\"0 0 1 1\"><path d=\"M0 0\"/></svg>"
            ),
            Some("image/svg+xml")
        );
        for bad in [
            &b"MZ\x90\x00 an executable"[..],
            b"<html><body>hi</body></html>",
            b"GIF89a",
            b"",
        ] {
            assert_eq!(favicon_type(bad), None);
        }
    }

    #[test]
    fn active_svg_is_refused() {
        let wrap = |inner: &str| {
            format!("<svg xmlns=\"http://www.w3.org/2000/svg\">{inner}</svg>").into_bytes()
        };
        for inner in [
            "<script>alert(1)</script>",
            "<rect onload=\"alert(1)\"/>",
            "<rect ONCLICK = 'x'/>",
            "<foreignObject><div/></foreignObject>",
            "<a href=\"javascript:alert(1)\"><rect/></a>",
            "<image href=\"https://evil.test/x.png\"/>",
            "<use href=\"https://evil.test/x.svg#a\"/>",
            "<style>@import url(https://evil.test/x.css);</style>",
        ] {
            assert_eq!(favicon_type(&wrap(inner)), None, "{inner}");
        }
        assert!(favicon_type(b"<svg><!DOCTYPE x [<!ENTITY a 'b'>]></svg>").is_none());
        // Words that merely contain "on" are not event handlers.
        assert_eq!(
            favicon_type(&wrap(
                "<path d=\"M0 0\" fill=\"none\" stroke-linecap=\"round\"/>"
            )),
            Some("image/svg+xml")
        );
    }

    #[test]
    fn accent_colours_are_strict() {
        assert!(valid_accent("#0C66E4") && valid_accent("#abcdef"));
        for bad in [
            "0C66E4",
            "#0C66E",
            "#0C66E4A",
            "#GGGGGG",
            "red",
            "url(x)",
            "#0C66E4;x",
        ] {
            assert!(!valid_accent(bad), "{bad}");
        }
    }
}
