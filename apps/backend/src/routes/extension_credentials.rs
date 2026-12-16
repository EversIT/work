//! Credentials of apps that work renews itself (`services::extensions::credentials`): their state, checking
//! one, disconnecting, and signing in to a service in the browser (authorization code with PKCE).
//!
//! The browser sign-in: the administrator asks for the address to go to (`authorize`, a signed-in request).
//! It carries a one-time `state` (only its hash is stored) that is tied to the administrator, to the
//! installation and credential, and to the browser through a cookie, and a PKCE challenge. The service sends
//! the browser back to one fixed address, the callback, which has no sign-in of its own: it is allowed to
//! act only if the state it brings is one that exists, is unused and unexpired, comes with the cookie that
//! belongs to it, and was made by someone who is still an administrator. Where the browser goes afterwards
//! is fixed, never taken from the request.

use axum::{
    extract::{Path, Query, State},
    http::{header::SET_COOKIE, HeaderMap, StatusCode},
    response::Response,
    Json,
};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use subtle::ConstantTimeEq;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use super::{
    admin::{audit, require_admin},
    OkOut,
};
use crate::{
    error::{ApiError, ApiResult},
    identity::oauth::{binding_cookie, pkce, read_cookie, redirect_to, BINDING_COOKIE},
    security::auth::{hash_token, random_token, AuthUser},
    services::extensions::{
        credentials::{self, Context},
        manifest::{Credential, Manifest},
    },
    state::AppState,
};

const STATE_MINUTES: i64 = 10;

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(authorize))
        .routes(routes!(check))
        .routes(routes!(disconnect))
        .routes(routes!(callback))
}

#[derive(Serialize, ToSchema)]
pub struct CredentialOut {
    pub key: String,
    #[schema(value_type = Object)]
    pub label: Value,
    /// `client_credentials`, `refresh_token` or `authorization_code`
    pub grant: String,
    /// `not_connected`, `connected` or `needs_reconnect` (the service refused the grant)
    pub status: String,
    /// Everything it is asked with is set: client id, client secret, refresh token as the grant needs.
    pub configured: bool,
    /// When the access token in hand runs out. Work renews it when it is used.
    pub expires_at: Option<DateTime<Utc>>,
    pub connected_at: Option<DateTime<Utc>>,
    /// The service's error code when it refused, never more.
    pub last_error: Option<String>,
    /// For a browser sign-in: the address the service must be told to send the browser back to.
    pub redirect_uri: Option<String>,
}

fn configured(c: &Credential, set: &dyn Fn(&str) -> bool) -> bool {
    set(&c.client_id)
        && c.client_secret.as_deref().is_none_or(set)
        && c.refresh_token.as_deref().is_none_or(set)
}

/// key, expires_at, connected_at, last_error, status, has tokens
type StatusRow = (
    String,
    Option<DateTime<Utc>>,
    Option<DateTime<Utc>>,
    Option<String>,
    String,
    bool,
);

/// The state of every credential of an app, for its settings. Never a token.
pub async fn statuses(
    s: &AppState,
    installation: Uuid,
    manifest: &Manifest,
    set: &(dyn Fn(&str) -> bool + Sync),
) -> ApiResult<Vec<CredentialOut>> {
    let rows: Vec<StatusRow> =
        sqlx::query_as(
            "SELECT key, expires_at, connected_at, last_error, status, (access_enc IS NOT NULL OR refresh_enc IS NOT NULL)
               FROM extension_credentials WHERE installation_id = $1",
        )
        .bind(installation)
        .fetch_all(&s.db)
        .await?;
    Ok(manifest
        .credentials
        .iter()
        .flatten()
        .map(|c| {
            let row = rows.iter().find(|r| r.0 == c.key);
            let status = match row {
                Some(r) if r.4 == "needs_connect" => "needs_reconnect",
                Some(r) if r.5 => "connected",
                _ => "not_connected",
            };
            CredentialOut {
                key: c.key.clone(),
                label: serde_json::to_value(&c.label).unwrap_or(Value::Null),
                grant: c.grant.clone(),
                status: status.to_owned(),
                configured: configured(c, set),
                expires_at: row.and_then(|r| r.1),
                connected_at: row.and_then(|r| r.2),
                last_error: row.and_then(|r| r.3.clone()),
                redirect_uri: (c.grant == "authorization_code")
                    .then(|| credentials::redirect_uri(s)),
            }
        })
        .collect())
}

/// The credential of an installation, with what it needs to be asked.
async fn find(s: &AppState, id: Uuid, key: &str) -> ApiResult<Context> {
    credentials::context(s, id, key)
        .await
        .ok_or(ApiError::NotFound)
}

fn ready(ctx: &Context) -> bool {
    let c = &ctx.cred;
    let set = |k: &str| ctx.text(k).is_some();
    configured(c, &set)
}

#[derive(Serialize, ToSchema)]
pub struct CredentialAuthorizeOut {
    /// Where to send the browser: the service's sign-in page.
    pub url: String,
}

/// Starts a sign-in at the service for an app. The answer is the address to open; it also sets the cookie
/// that ties the sign-in to this browser.
#[utoipa::path(post, operation_id = "authorizeAppCredential", path = "/admin/extensions/apps/{id}/credentials/{key}/authorize", tag = "extensions",
    params(("id" = Uuid, Path), ("key" = String, Path)),
    responses((status = 200, body = CredentialAuthorizeOut), (status = 400), (status = 404)), security(("bearer" = [])))]
async fn authorize(
    State(s): State<AppState>,
    user: AuthUser,
    Path((id, key)): Path<(Uuid, String)>,
) -> ApiResult<(
    StatusCode,
    [(axum::http::HeaderName, axum::http::HeaderValue); 1],
    Json<CredentialAuthorizeOut>,
)> {
    require_admin(&s, &user).await?;
    user.require_session()?;
    let ctx = find(&s, id, &key).await?;
    let Some(authorize_url) = ctx
        .cred
        .authorize_url
        .as_deref()
        .filter(|_| ctx.cred.grant == "authorization_code")
    else {
        return Err(ApiError::BadRequest(
            "invalid: this credential has no sign-in".into(),
        ));
    };
    if !ready(&ctx) {
        return Err(ApiError::BadRequest(
            "invalid: fill in the settings of this credential first".into(),
        ));
    }
    let (verifier, challenge) = pkce();
    let (state, binding) = (random_token(), random_token());
    sqlx::query("DELETE FROM extension_oauth_states WHERE expires_at < now() OR (installation_id = $1 AND key = $2 AND user_id = $3)")
        .bind(id)
        .bind(&key)
        .bind(user.id)
        .execute(&s.db)
        .await?;
    sqlx::query(
        "INSERT INTO extension_oauth_states (state_hash, installation_id, key, user_id, binding_hash, code_verifier, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(hash_token(&state))
    .bind(id)
    .bind(&key)
    .bind(user.id)
    .bind(hash_token(&binding))
    .bind(&verifier)
    .bind(Utc::now() + Duration::minutes(STATE_MINUTES))
    .execute(&s.db)
    .await?;
    let mut url = url::Url::parse(authorize_url).map_err(|e| ApiError::Internal(Box::new(e)))?;
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("response_type", "code")
            .append_pair(
                "client_id",
                ctx.text(&ctx.cred.client_id).unwrap_or_default(),
            )
            .append_pair("redirect_uri", &credentials::redirect_uri(&s))
            .append_pair("state", &state)
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256");
        let scopes = ctx.cred.scopes.as_deref().unwrap_or_default();
        if !scopes.is_empty() {
            q.append_pair("scope", &scopes.join(" "));
        }
    }
    audit(
        &s,
        user.id,
        "extension.credential",
        Some(ctx.ext_id.clone()),
        json!({"credential": key, "event": "sign_in_started"}),
    )
    .await?;
    Ok((
        StatusCode::OK,
        [(
            SET_COOKIE,
            binding_cookie(&s, &binding, STATE_MINUTES * 60, false),
        )],
        Json(CredentialAuthorizeOut { url: url.into() }),
    ))
}

/// Asks the service for a token now (for a credential that needs no person), to see that it works.
#[utoipa::path(post, operation_id = "checkAppCredential", path = "/admin/extensions/apps/{id}/credentials/{key}/check", tag = "extensions",
    params(("id" = Uuid, Path), ("key" = String, Path)),
    responses((status = 200, body = OkOut), (status = 400), (status = 404)), security(("bearer" = [])))]
async fn check(
    State(s): State<AppState>,
    user: AuthUser,
    Path((id, key)): Path<(Uuid, String)>,
) -> ApiResult<Json<OkOut>> {
    require_admin(&s, &user).await?;
    user.require_session()?;
    let ctx = find(&s, id, &key).await?;
    if !ready(&ctx) {
        return Err(ApiError::BadRequest(
            "invalid: fill in the settings of this credential first".into(),
        ));
    }
    credentials::check(&s, id, &key, user.id)
        .await
        .map_err(|m| ApiError::BadRequest(m.to_owned()))?;
    Ok(Json(OkOut { ok: true }))
}

/// Forgets the tokens of a credential. The app is not given one until it is connected again.
#[utoipa::path(delete, operation_id = "disconnectAppCredential", path = "/admin/extensions/apps/{id}/credentials/{key}", tag = "extensions",
    params(("id" = Uuid, Path), ("key" = String, Path)),
    responses((status = 200, body = OkOut), (status = 404)), security(("bearer" = [])))]
async fn disconnect(
    State(s): State<AppState>,
    user: AuthUser,
    Path((id, key)): Path<(Uuid, String)>,
) -> ApiResult<Json<OkOut>> {
    require_admin(&s, &user).await?;
    user.require_session()?;
    let ctx = find(&s, id, &key).await?;
    credentials::forget(&s, id, std::slice::from_ref(&key)).await?;
    audit(
        &s,
        user.id,
        "extension.credential",
        Some(ctx.ext_id),
        json!({"credential": key, "event": "disconnected"}),
    )
    .await?;
    Ok(Json(OkOut { ok: true }))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

type StateRow = (Uuid, String, Uuid, Vec<u8>, String);

/// Where the service sends the browser back to. No sign-in is needed or used here: see the top of this
/// file for what lets it act. The browser is then sent to a fixed page of the interface.
#[utoipa::path(get, operation_id = "appCredentialCallback", path = "/auth/extensions/oauth/callback", tag = "extensions",
    params(CallbackQuery), responses((status = 302)))]
async fn callback(
    State(s): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<CallbackQuery>,
) -> Response {
    let back = |outcome: &str, key: Option<&str>| {
        let mut to = format!("{}/admin/apps?{outcome}", s.config.frontend_url);
        if let Some(k) = key {
            to.push_str(&format!("={k}"));
        }
        redirect_to(&to, vec![binding_cookie(&s, "", 0, false)])
    };
    let Some(state) = q
        .state
        .as_deref()
        .filter(|t| !t.is_empty() && t.len() <= 200)
    else {
        return back("connect_error", Some("state"));
    };
    // Used once, whatever comes of it.
    let row: Option<StateRow> = sqlx::query_as(
        "DELETE FROM extension_oauth_states WHERE state_hash = $1 AND expires_at > now()
         RETURNING installation_id, key, user_id, binding_hash, code_verifier",
    )
    .bind(hash_token(state))
    .fetch_optional(&s.db)
    .await
    .ok()
    .flatten();
    let Some((installation, key, user_id, binding_hash, verifier)) = row else {
        return back("connect_error", Some("expired"));
    };
    let same_browser = read_cookie(&headers, BINDING_COOKIE)
        .is_some_and(|c| bool::from(binding_hash.ct_eq(&hash_token(&c))));
    let admin: Option<(bool,)> = sqlx::query_as(
        "SELECT is_instance_admin FROM users WHERE id = $1 AND deleted_at IS NULL AND disabled_at IS NULL",
    )
    .bind(user_id)
    .fetch_optional(&s.db)
    .await
    .ok()
    .flatten();
    if !same_browser || !matches!(admin, Some((true,))) {
        return back("connect_error", Some("browser"));
    }
    // The key is the one the state was made for, so it is safe to show.
    let code = q
        .code
        .as_deref()
        .filter(|c| !c.is_empty() && c.len() <= 4000);
    if q.error.is_some() || code.is_none() {
        return back("connect_error", Some(&key));
    }
    match credentials::exchange(
        &s,
        installation,
        &key,
        code.unwrap_or_default(),
        &verifier,
        user_id,
    )
    .await
    {
        Ok(()) => back("connected", Some(&key)),
        Err(_) => back("connect_error", Some(&key)),
    }
}
