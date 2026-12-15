//! Apps that run their own server: the administrator's settings for one, connecting it (the
//! `installed` call hands it the secret that signs everything work sends it), and `app.call`, the
//! bridge's way for a page to ask its own server something as the signed-in person.

use std::collections::BTreeMap;

use std::net::SocketAddr;

use axum::{
    extract::{ConnectInfo, Path, State},
    http::{header, HeaderMap},
    Json,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use super::{
    admin::{audit, require_admin},
    OkOut,
};
use crate::{
    error::{ApiError, ApiResult},
    security::{auth::AuthUser, ssrf},
    services::extensions::{
        host_api::Person,
        manifest::{Manifest, RuntimeType, Setting},
        runtime,
        wasm::Caller,
    },
    state::AppState,
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(get_settings, put_settings))
        .routes(routes!(connect_app))
        .routes(routes!(app_call))
        // Not part of the API description: it has no sign-in, and what it takes is the app's business.
        .route(
            "/apps/{id}/hooks/{name}",
            axum::routing::post(hook).layer(axum::extract::DefaultBodyLimit::max(HOOK_BYTES)),
        )
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    ext_id: String,
    status: String,
    manifest: Value,
    granted_scopes: Value,
    secret_enc: Option<Vec<u8>>,
    settings: Value,
    settings_enc: Option<Vec<u8>>,
    allow_private: bool,
    connected: bool,
    granted_egress: Value,
    sha256: String,
    storage_key: String,
}

const ROW: &str = "SELECT i.id, i.ext_id, i.status, p.manifest, i.granted_scopes, i.secret_enc, i.settings, i.settings_enc,
    i.allow_private, i.connected_at IS NOT NULL AS connected, i.granted_egress, p.sha256, p.storage_key
    FROM extension_installations i JOIN extension_packages p ON p.id = i.package_id WHERE i.id = $1";

struct App {
    row: Row,
    manifest: Manifest,
}

async fn load(s: &AppState, id: Uuid) -> ApiResult<App> {
    let row: Row = sqlx::query_as(ROW)
        .bind(id)
        .fetch_optional(&s.db)
        .await?
        .ok_or(ApiError::NotFound)?;
    let manifest = Manifest::parse(
        &serde_json::to_vec(&row.manifest).map_err(|e| ApiError::Internal(Box::new(e)))?,
    )
    .map_err(|e| ApiError::Internal(Box::new(e)))?;
    Ok(App { row, manifest })
}

fn key(s: &AppState) -> ApiResult<&[u8; 32]> {
    s.config.encryption_key.as_ref().ok_or_else(|| {
        ApiError::BadRequest(
            "apps with their own server or with secret settings need WORK_ENCRYPTION_KEY".into(),
        )
    })
}

impl App {
    /// Settings belong to apps with their own server and to apps that run in the instance.
    fn has_settings(&self) -> ApiResult<()> {
        if matches!(
            self.manifest.runtime.kind,
            RuntimeType::Http | RuntimeType::Wasm
        ) {
            Ok(())
        } else {
            Err(ApiError::NotFound)
        }
    }

    fn http(&self) -> ApiResult<()> {
        if self.manifest.runtime.kind == RuntimeType::Http {
            Ok(())
        } else {
            Err(ApiError::NotFound)
        }
    }

    /// Plain and secret values together, for building a request. Never sent to a browser.
    fn values(&self, s: &AppState) -> ApiResult<BTreeMap<String, Value>> {
        let mut all: BTreeMap<String, Value> =
            serde_json::from_value(self.row.settings.clone()).unwrap_or_default();
        if let Some(sealed) = &self.row.settings_enc {
            all.extend(runtime::open_settings(key(s)?, self.row.id, sealed));
        }
        Ok(all)
    }

    fn secret(&self, s: &AppState) -> ApiResult<String> {
        let sealed = self.row.secret_enc.as_deref().ok_or(ApiError::NotFound)?;
        runtime::open_secret(key(s)?, self.row.id, sealed)
            .ok_or_else(|| ApiError::Internal(Box::new(std::io::Error::other("secret"))))
    }

    fn setting(&self, k: &str) -> Option<&Setting> {
        self.manifest.settings.iter().flatten().find(|x| x.key == k)
    }

    /// The setting the server's address comes from, if it is a reference.
    fn address_key(&self) -> Option<String> {
        self.manifest
            .runtime
            .http
            .as_ref()?
            .base_url
            .strip_prefix("{{settings.")?
            .strip_suffix("}}")
            .map(str::to_owned)
    }
}

// ---- settings --------------------------------------------------------------------------------------

#[derive(Serialize, ToSchema)]
pub struct AppSettingFieldOut {
    pub key: String,
    #[schema(value_type = Object)]
    pub label: Value,
    #[schema(value_type = Object)]
    pub help: Value,
    /// `string`, `number`, `boolean`, `url` or `select`
    pub r#type: String,
    pub required: bool,
    pub secret: bool,
    pub options: Vec<String>,
    /// The value; a secret is never returned, only whether it is set.
    #[schema(value_type = Object)]
    pub value: Value,
    pub is_set: bool,
}

#[derive(Serialize, ToSchema)]
pub struct AppSettingsOut {
    pub fields: Vec<AppSettingFieldOut>,
    /// The administrator agreed to a server on an internal address.
    pub allow_private: bool,
    /// The `installed` call reached the app: it has its secret.
    pub connected: bool,
    /// The app declares an `installed` call, so it can be connected.
    pub can_connect: bool,
}

#[utoipa::path(get, operation_id = "getAppSettings", path = "/admin/extensions/apps/{id}/settings", tag = "extensions",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = AppSettingsOut), (status = 404)), security(("bearer" = [])))]
async fn get_settings(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<AppSettingsOut>> {
    require_admin(&s, &user).await?;
    let app = load(&s, id).await?;
    app.has_settings()?;
    let values = app.values(&s)?;
    let fields = app
        .manifest
        .settings
        .iter()
        .flatten()
        .map(|f| {
            let secret = f.secret.unwrap_or(false);
            let v = values.get(&f.key);
            AppSettingFieldOut {
                key: f.key.clone(),
                label: serde_json::to_value(&f.label).unwrap_or(Value::Null),
                help: serde_json::to_value(&f.help).unwrap_or(Value::Null),
                r#type: f.kind.clone(),
                required: f.required.unwrap_or(false),
                secret,
                options: f.options.clone().unwrap_or_default(),
                value: if secret {
                    Value::Null
                } else {
                    v.cloned()
                        .or_else(|| f.default.clone())
                        .unwrap_or(Value::Null)
                },
                is_set: v.is_some(),
            }
        })
        .collect();
    Ok(Json(AppSettingsOut {
        fields,
        allow_private: app.row.allow_private,
        connected: app.row.connected,
        can_connect: runtime::lifecycle_path(&app.manifest, "installed").is_some(),
    }))
}

#[derive(Deserialize, ToSchema)]
pub struct AppSettingsIn {
    /// Only the keys that change. `null` removes a value; a key that is left out stays as it is.
    #[schema(value_type = Object)]
    pub values: BTreeMap<String, Value>,
    /// Agree (or not) to a server on an internal address. This lets work reach the internal network
    /// on behalf of this app.
    pub allow_private: Option<bool>,
}

fn check_value(s: &AppState, f: &Setting, v: &Value) -> ApiResult<()> {
    let bad = || ApiError::BadRequest(format!("invalid: the value of `{}`", f.key));
    match f.kind.as_str() {
        "string" => match v.as_str() {
            // A secret ends up in a header: plain printable text, nothing that could end the line.
            Some(t)
                if t.len() <= 2000
                    && (!f.secret.unwrap_or(false)
                        || t.bytes().all(|b| (0x20..0x7f).contains(&b))) =>
            {
                Ok(())
            }
            _ => Err(bad()),
        },
        "url" => match v.as_str() {
            Some(t) => ssrf::validate_url(t, s.config.extensions_allow_http)
                .map(|_| ())
                .map_err(|_| bad()),
            None => Err(bad()),
        },
        "number" => v.is_number().then_some(()).ok_or_else(bad),
        "boolean" => v.is_boolean().then_some(()).ok_or_else(bad),
        "select" => match v.as_str() {
            Some(t) if f.options.iter().flatten().any(|o| o == t) => Ok(()),
            _ => Err(bad()),
        },
        _ => Err(bad()),
    }
}

#[utoipa::path(put, operation_id = "putAppSettings", path = "/admin/extensions/apps/{id}/settings", tag = "extensions",
    params(("id" = Uuid, Path)), request_body = AppSettingsIn,
    responses((status = 200, body = OkOut), (status = 400), (status = 404)), security(("bearer" = [])))]
async fn put_settings(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<AppSettingsIn>,
) -> ApiResult<Json<OkOut>> {
    require_admin(&s, &user).await?;
    user.require_session()?;
    let app = load(&s, id).await?;
    app.has_settings()?;
    if b.allow_private.is_some() && app.http().is_err() {
        return Err(ApiError::BadRequest(
            "invalid: only an app with its own server can be allowed internal addresses".into(),
        ));
    }
    let enc = s.config.encryption_key.as_ref();
    let mut plain: BTreeMap<String, Value> =
        serde_json::from_value(app.row.settings.clone()).unwrap_or_default();
    let mut secret: BTreeMap<String, Value> = app
        .row
        .settings_enc
        .as_deref()
        .zip(enc)
        .map(|(d, k)| runtime::open_settings(k, id, d))
        .unwrap_or_default();
    for (k, v) in &b.values {
        let f = app
            .setting(k)
            .ok_or_else(|| ApiError::BadRequest(format!("invalid: no setting `{k}`")))?;
        let target = if f.secret.unwrap_or(false) {
            // Only with the key can a secret be kept; refuse before anything is written.
            key(&s)?;
            &mut secret
        } else {
            &mut plain
        };
        if v.is_null() {
            target.remove(k);
        } else {
            check_value(&s, f, v)?;
            target.insert(k.clone(), v.clone());
        }
    }
    // A server at another address has not been told the secret: connect again.
    let moved = app.address_key().is_some_and(|k| b.values.contains_key(&k));
    sqlx::query(
        "UPDATE extension_installations SET settings = $2, settings_enc = $3,
             allow_private = COALESCE($4, allow_private),
             connected_at = CASE WHEN $5 OR ($4 IS NOT NULL AND $4 <> allow_private) THEN NULL ELSE connected_at END,
             updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(json!(plain))
    .bind(match (enc, secret.is_empty()) {
        (Some(k), false) => Some(runtime::seal_settings(k, id, &secret)),
        _ => None,
    })
    .bind(b.allow_private)
    .bind(moved)
    .execute(&s.db)
    .await?;
    // The keys and the choice are written down, never the values.
    audit(
        &s,
        user.id,
        "extension.settings",
        Some(app.row.ext_id),
        json!({"keys": b.values.keys().collect::<Vec<_>>(), "allowPrivate": b.allow_private}),
    )
    .await?;
    Ok(Json(OkOut { ok: true }))
}

// ---- connecting ------------------------------------------------------------------------------------

/// Calls the app's `installed` endpoint and hands it the secret. From then on work calls the app.
#[utoipa::path(post, operation_id = "connectApp", path = "/admin/extensions/apps/{id}/connect", tag = "extensions",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = OkOut), (status = 400), (status = 404)), security(("bearer" = [])))]
async fn connect_app(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    require_admin(&s, &user).await?;
    user.require_session()?;
    let app = load(&s, id).await?;
    app.http()?;
    let path = runtime::lifecycle_path(&app.manifest, "installed")
        .ok_or_else(|| ApiError::BadRequest("this app has no installed call".into()))?;
    for f in app.manifest.settings.iter().flatten() {
        if f.required.unwrap_or(false) && !app.values(&s)?.contains_key(&f.key) {
            return Err(ApiError::BadRequest(format!(
                "invalid: `{}` is not set",
                f.key
            )));
        }
    }
    let url = runtime::target(&app.manifest, &app.values(&s)?, path, false)
        .map_err(|e| ApiError::BadRequest(e.to_string()))?;
    let secret = app.secret(&s)?;
    let body = serde_json::to_vec(&json!({
        "event": "installed",
        "installation": id,
        "app": app.row.ext_id,
        "version": app.manifest.version,
        "secret": secret,
        "workUrl": s.config.frontend_url,
    }))
    .map_err(|e| ApiError::Internal(Box::new(e)))?;
    let answer = runtime::post(&s, id, &secret, &url, body, app.row.allow_private)
        .await
        .map_err(|e| ApiError::BadRequest(e.to_string()))?;
    if !(200..300).contains(&answer.status) {
        return Err(ApiError::BadRequest(format!(
            "the app answered {} to the installed call",
            answer.status
        )));
    }
    sqlx::query("UPDATE extension_installations SET connected_at = now() WHERE id = $1")
        .bind(id)
        .execute(&s.db)
        .await?;
    audit(
        &s,
        user.id,
        "extension.connect",
        Some(app.row.ext_id),
        json!({}),
    )
    .await?;
    Ok(Json(OkOut { ok: true }))
}

// ---- app.call ----------------------------------------------------------------------------------------

#[derive(Deserialize, ToSchema)]
pub struct AppCallIn {
    /// `GET`, `POST`, `PUT`, `PATCH` or `DELETE`: what the app's server (or module) is asked to do.
    pub method: String,
    /// Under the app's page prefix, for example `/report`.
    pub path: String,
    #[schema(value_type = Option<Object>)]
    pub query: Option<BTreeMap<String, Value>>,
    #[schema(value_type = Option<Object>)]
    pub body: Option<Value>,
}

#[derive(Serialize, ToSchema)]
pub struct AppCallOut {
    /// What the app's server answered.
    pub status: u16,
    #[schema(value_type = Object)]
    pub body: Value,
}

/// Asks the app's own server something on behalf of the signed-in person. work sends one signed POST
/// to the server: the method, query and body of the call and the person are inside the signed body,
/// so the server can trust who is asking. The server's answer is passed back, at most 1 MiB.
/// An app of runtime `wasm` has no server: its module is run for the call instead (a fresh instance,
/// the same envelope with the `path` in it) and answers `{status, body}` the same way. 502 if the
/// module failed or did not answer in time, 503 if all slots for modules are busy.
#[utoipa::path(post, operation_id = "appCall", path = "/apps/{id}/call", tag = "extensions",
    params(("id" = Uuid, Path)), request_body = AppCallIn,
    responses((status = 200, body = AppCallOut), (status = 400), (status = 404), (status = 429), (status = 502), (status = 503)),
    security(("bearer" = [])))]
async fn app_call(
    State(s): State<AppState>,
    user: AuthUser,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(input): Json<AppCallIn>,
) -> ApiResult<Json<AppCallOut>> {
    user.require_session()?;
    let app = load(&s, id).await?;
    if app.row.status != "enabled" {
        return Err(ApiError::NotFound);
    }
    let wasm = match app.manifest.runtime.kind {
        RuntimeType::Http => {
            if !app.row.connected {
                return Err(ApiError::NotFound);
            }
            false
        }
        RuntimeType::Wasm => true,
        RuntimeType::Ui => return Err(ApiError::NotFound),
    };
    if !s.api_limiter.check(&format!("app-call:{}", user.id)).await {
        return Err(ApiError::TooManyRequests);
    }
    let method = input.method.to_ascii_uppercase();
    if !matches!(method.as_str(), "GET" | "POST" | "PUT" | "PATCH" | "DELETE") {
        return Err(ApiError::BadRequest("invalid: the method".into()));
    }
    if !runtime::valid_call_path(&input.path) {
        return Err(ApiError::BadRequest(
            "invalid: the path is not allowed".into(),
        ));
    }
    // What the server learns about the person depends on what it was granted.
    let me: (String, String, String) =
        sqlx::query_as("SELECT email::text, first_name, last_name FROM users WHERE id = $1")
            .bind(user.id)
            .fetch_one(&s.db)
            .await?;
    let mut who = json!({"id": user.id, "displayName": format!("{} {}", me.1, me.2).trim()});
    let scopes: Vec<String> =
        serde_json::from_value(app.row.granted_scopes.clone()).unwrap_or_default();
    if scopes.iter().any(|g| g == "read:user") {
        who["email"] = json!(me.0);
    }
    let mut envelope = json!({
        "event": "call",
        "method": method,
        "query": input.query.unwrap_or_default(),
        "body": input.body,
        "user": who,
    });
    if wasm {
        // A module has no address to be called at: the path is part of what it is told.
        envelope["path"] = json!(input.path);
        let request = serde_json::to_vec(&envelope).map_err(|e| ApiError::Internal(Box::new(e)))?;
        // What the module may read of its settings; the secrets stay on this side, for `fetch`.
        let values = app.values(&s)?;
        let (mut settings, mut secrets) = (BTreeMap::new(), BTreeMap::new());
        for f in app.manifest.settings.iter().flatten() {
            if f.secret.unwrap_or(false) {
                if let Some(Value::String(v)) = values.get(&f.key) {
                    secrets.insert(f.key.clone(), v.clone());
                }
            } else if let Some(v) = values.get(&f.key).or(f.default.as_ref()) {
                settings.insert(f.key.clone(), v.clone());
            }
        }
        // The module acts as the person: their own session, within the scopes the app was granted.
        let caller = Caller {
            state: s.clone(),
            person: Person {
                id: user.id,
                authorization: headers.get(header::AUTHORIZATION).cloned(),
                forwarded_for: headers.get_all("x-forwarded-for").iter().cloned().collect(),
                peer,
            },
            installation: app.row.id,
            ext_id: app.row.ext_id.clone(),
            version: app.manifest.version.clone(),
            granted: scopes.clone(),
            egress: serde_json::from_value(app.row.granted_egress.clone()).unwrap_or_default(),
            settings,
            secrets,
            handle: tokio::runtime::Handle::current(),
        };
        return call_module(&s, &app, request, caller).await;
    }
    let url = runtime::target(&app.manifest, &app.values(&s)?, &input.path, true)
        .map_err(|e| ApiError::BadRequest(e.to_string()))?;
    let answer = runtime::post(
        &s,
        id,
        &app.secret(&s)?,
        &url,
        serde_json::to_vec(&envelope).map_err(|e| ApiError::Internal(Box::new(e)))?,
        app.row.allow_private,
    )
    .await
    .map_err(|e| ApiError::BadRequest(e.to_string()))?;
    let body = if answer.body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&answer.body)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&answer.body).into_owned()))
    };
    Ok(Json(AppCallOut {
        status: answer.status,
        body,
    }))
}

/// Runs the module of an app for one call. What went wrong stays in the log: the caller learns only
/// that the app did not answer.
async fn call_module(
    s: &AppState,
    app: &App,
    request: Vec<u8>,
    caller: Caller,
) -> ApiResult<Json<AppCallOut>> {
    use crate::services::extensions::wasm::{Limits, WasmError};
    let Some(w) = &app.manifest.runtime.wasm else {
        return Err(ApiError::NotFound);
    };
    let limits = Limits::of(w.limits.as_ref());
    let fail = |e: WasmError| {
        tracing::warn!(app = %app.row.id, ext = %app.row.ext_id, "app module: {e}");
        match e {
            WasmError::Busy => ApiError::Unavailable("the app is busy, try again"),
            _ => ApiError::BadGateway("the app did not answer"),
        }
    };
    let component = {
        // The bytes come from file storage; they must be the package the hash names.
        let sha = app.row.sha256.clone();
        match s.wasm.component_if_ready(&sha) {
            Some(c) => c,
            None => {
                let key = app
                    .row
                    .storage_key
                    .parse::<Uuid>()
                    .map_err(|e| ApiError::Internal(Box::new(e)))?;
                let bytes = s.storage.get(key).await?;
                if crate::services::extensions::sign::sha256_hex(&bytes) != sha {
                    return Err(ApiError::Internal(Box::new(std::io::Error::other(
                        "a stored package does not match its hash",
                    ))));
                }
                s.wasm
                    .component(&sha, bytes, &w.module)
                    .await
                    .map_err(fail)?
            }
        }
    };
    let answer = s
        .wasm
        .call(component, request, limits, Some(caller))
        .await
        .map_err(fail)?;
    Ok(Json(AppCallOut {
        status: answer["status"].as_u64().unwrap_or(502) as u16,
        body: answer.get("body").cloned().unwrap_or(Value::Null),
    }))
}

// ---- calls from outside to an app --------------------------------------------------------------------

/// What an outside caller may send: a webhook is small.
const HOOK_BYTES: usize = 256 * 1024;

/// The headers of the caller that are passed on: what webhook senders sign or name their event with.
/// Never cookies, authorization or anything else.
const HOOK_HEADERS: &[&str] = &[
    "content-type",
    "user-agent",
    "x-request-id",
    "x-hub-signature",
    "x-hub-signature-256",
    "x-github-event",
    "x-github-delivery",
    "x-gitlab-token",
    "x-gitlab-event",
    "stripe-signature",
    "x-slack-signature",
    "x-slack-request-timestamp",
    "x-signature",
    "x-webhook-signature",
    "x-webhook-id",
    "x-webhook-timestamp",
];

/// `POST /api/v1/apps/{id}/hooks/{name}`, with no sign-in: an outside service calls an endpoint an app
/// declared (`contributes.endpoints`, scope `network:inbound`). work checks nothing about who calls: it
/// only limits size and rate and passes the call on to the app's server, signed as every call is, with
/// the original body (so the app can verify the sender's own signature) and a fixed set of headers. The
/// app decides what to trust. The caller learns only whether it worked.
async fn hook(
    State(s): State<AppState>,
    axum::extract::ConnectInfo(peer): axum::extract::ConnectInfo<std::net::SocketAddr>,
    headers: axum::http::HeaderMap,
    Path((id, name)): Path<(Uuid, String)>,
    axum::extract::RawQuery(query): axum::extract::RawQuery,
    body: axum::body::Bytes,
) -> ApiResult<(axum::http::StatusCode, Json<Value>)> {
    use axum::http::StatusCode;
    let ip = crate::security::client_ip::client_ip(&s.config, &headers, peer);
    if !s.hook_limiter.check(&format!("ip:{ip}")).await
        || !s.app_hook_limiter.check(&format!("app:{id}")).await
    {
        return Err(ApiError::TooManyRequests);
    }
    // An app that is off, not connected, without the scope or the endpoint looks like nothing.
    let app = load(&s, id).await?;
    let scopes: Vec<String> =
        serde_json::from_value(app.row.granted_scopes.clone()).unwrap_or_default();
    let endpoint = app
        .manifest
        .contributes
        .as_ref()
        .and_then(|c| c.endpoints.as_ref())
        .and_then(|l| l.iter().find(|e| e.name == name));
    let (Some(endpoint), true) = (endpoint, app.row.status == "enabled" && app.row.connected)
    else {
        return Err(ApiError::NotFound);
    };
    if app.http().is_err() || !scopes.iter().any(|g| g == "network:inbound") {
        return Err(ApiError::NotFound);
    }
    if query.as_deref().is_some_and(|q| q.len() > 2000) {
        return Err(ApiError::NotFound);
    }

    let mut passed = serde_json::Map::new();
    for h in HOOK_HEADERS {
        if let Some(v) = headers.get(*h).and_then(|v| v.to_str().ok()) {
            passed.insert(
                (*h).to_owned(),
                Value::String(v.chars().take(500).collect()),
            );
        }
    }
    let (text, encoding) = match std::str::from_utf8(&body) {
        Ok(t) => (t.to_owned(), "utf8"),
        Err(_) => (
            base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &body),
            "base64",
        ),
    };
    let envelope = json!({
        "event": "hook",
        "endpoint": name,
        "method": "POST",
        "query": query.unwrap_or_default(),
        "headers": passed,
        "body": text,
        "bodyEncoding": encoding,
    });
    let url = runtime::target(&app.manifest, &app.values(&s)?, &endpoint.path, false)
        .map_err(|_| ApiError::NotFound)?;
    let answer = runtime::post_event(
        &s,
        id,
        &app.secret(&s)?,
        &url,
        "hook",
        serde_json::to_vec(&envelope).map_err(|e| ApiError::Internal(Box::new(e)))?,
        app.row.allow_private,
    )
    .await;
    // What the app said stays with the app: the caller learns whether it worked.
    Ok(match answer {
        Ok(a) if (200..300).contains(&a.status) => (StatusCode::OK, Json(json!({"ok": true}))),
        Ok(a) if (400..500).contains(&a.status) => (
            StatusCode::from_u16(a.status).unwrap_or(StatusCode::BAD_REQUEST),
            Json(json!({"ok": false})),
        ),
        _ => (StatusCode::BAD_GATEWAY, Json(json!({"ok": false}))),
    })
}
