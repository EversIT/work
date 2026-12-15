//! What installed apps give to everybody who uses work (not only administrators): the list of pages
//! they contribute, the address a page is framed from, the page files themselves, and the app's own
//! key-value storage behind the bridge's `storage.*`.
//!
//! An app acts for the signed-in person and only within the scopes an administrator granted: every
//! route here reads the grant from the database, never from the request.

use std::{collections::BTreeMap, net::SocketAddr};

use axum::{
    body::Body,
    extract::{ConnectInfo, Path, State},
    http::{header, HeaderMap, HeaderValue, Request, Response, StatusCode},
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tower::ServiceExt;
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use super::{
    admin::{audit, require_admin},
    OkOut,
};
use crate::{
    error::{ApiError, ApiResult},
    security::auth::AuthUser,
    services::extensions::{
        api_scopes::{self, Refused},
        manifest::{valid_path, Manifest, Page},
        pages,
    },
    state::AppState,
};

/// Put on a response that may be framed by work's own pages; `app.rs` then sends
/// `X-Frame-Options: SAMEORIGIN` instead of `DENY`.
#[derive(Clone, Copy)]
pub struct AllowFraming;

/// The policy of an app's page: no network at all (the page uses the bridge), only its own files, and
/// `sandbox` so that the page is cut off from work's origin even when it is opened outside a frame.
const PAGE_CSP: &str = "sandbox allow-scripts; default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self'; connect-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'self'";

const DEFAULT_QUOTA_KIB: i64 = 1024;
const MAX_VALUE_BYTES: usize = 64 * 1024;

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(contributions))
        .routes(routes!(ui_token))
        .routes(routes!(storage_get))
        .routes(routes!(storage_set))
        .routes(routes!(storage_delete))
        .routes(routes!(storage_list))
        .routes(routes!(app_api))
        // The files are not part of the API description: they are what a frame loads.
        .route(
            "/apps/{id}/ui/{token}/{*path}",
            axum::routing::get(serve_page),
        )
}

// ---- installations -----------------------------------------------------------------------------

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    ext_id: String,
    package_id: Uuid,
    granted_scopes: Value,
    manifest: Value,
    sha256: String,
    storage_key: String,
}

struct Installation {
    id: Uuid,
    ext_id: String,
    package_id: Uuid,
    scopes: Vec<String>,
    manifest: Manifest,
    sha256: String,
    storage_key: String,
}

const ENABLED_ONE: &str = "SELECT i.id, i.ext_id, i.package_id, i.granted_scopes, p.manifest, p.sha256, p.storage_key
    FROM extension_installations i JOIN extension_packages p ON p.id = i.package_id WHERE i.status = 'enabled' AND i.id = $1";
const ENABLED_ALL: &str = "SELECT i.id, i.ext_id, i.package_id, i.granted_scopes, p.manifest, p.sha256, p.storage_key
    FROM extension_installations i JOIN extension_packages p ON p.id = i.package_id WHERE i.status = 'enabled' ORDER BY i.ext_id";

fn parse(r: Row) -> ApiResult<Installation> {
    let manifest = Manifest::parse(
        &serde_json::to_vec(&r.manifest).map_err(|e| ApiError::Internal(Box::new(e)))?,
    )
    .map_err(|e| ApiError::Internal(Box::new(e)))?;
    Ok(Installation {
        id: r.id,
        ext_id: r.ext_id,
        package_id: r.package_id,
        scopes: serde_json::from_value(r.granted_scopes).unwrap_or_default(),
        manifest,
        sha256: r.sha256,
        storage_key: r.storage_key,
    })
}

/// An enabled installation, or 404: a disabled or removed app does not announce itself.
async fn enabled(s: &AppState, id: Uuid) -> ApiResult<Installation> {
    let row: Option<Row> = sqlx::query_as(ENABLED_ONE)
        .bind(id)
        .fetch_optional(&s.db)
        .await?;
    parse(row.ok_or(ApiError::NotFound)?)
}

impl Installation {
    fn granted(&self, scope: &str) -> bool {
        self.scopes.iter().any(|g| g == scope)
    }
    fn need(&self, scope: &str) -> ApiResult<()> {
        if self.granted(scope) {
            Ok(())
        } else {
            Err(ApiError::Forbidden)
        }
    }
}

// ---- the pages apps contribute -------------------------------------------------------------------

#[derive(Serialize, ToSchema)]
pub struct AppPageOut {
    /// `issuePanel`, `projectPage`, `adminPage` or `userPage`
    pub kind: String,
    pub id: String,
    #[schema(value_type = Object)]
    pub title: Value,
    pub icon: Option<String>,
    /// The most height the page may ask for, in pixels.
    pub height: Option<u32>,
    #[schema(value_type = Object)]
    pub when: Value,
}

#[derive(Serialize, ToSchema)]
pub struct ContributionOut {
    pub installation_id: Uuid,
    pub ext_id: String,
    pub name: String,
    pub version: String,
    /// What the administrator granted, so a host can offer the app only what it may use.
    pub scopes: Vec<String>,
    /// `ui`, `http` or `wasm`: whether the app has a server work can ask (`app.call`).
    pub runtime: String,
    pub pages: Vec<AppPageOut>,
    /// Issue actions that open a page of the app in a dialog.
    pub actions: Vec<AppActionOut>,
}

#[derive(Serialize, ToSchema)]
pub struct AppActionOut {
    pub id: String,
    #[schema(value_type = Object)]
    pub title: Value,
}

/// The issue actions that have a page to open.
fn actions_of(m: &Manifest) -> Vec<AppActionOut> {
    m.contributes
        .iter()
        .flat_map(|c| c.issue_actions.iter().flatten())
        .filter(|a| a.entry.is_some())
        .map(|a| AppActionOut {
            id: a.id.clone(),
            title: serde_json::to_value(&a.title).unwrap_or(Value::Null),
        })
        .collect()
}

fn pages_of(m: &Manifest, admin: bool) -> Vec<AppPageOut> {
    let Some(c) = &m.contributes else {
        return vec![];
    };
    let mut out = Vec::new();
    let mut add = |kind: &str, list: &Option<Vec<Page>>| {
        for p in list.iter().flatten() {
            out.push(AppPageOut {
                kind: kind.to_owned(),
                id: p.id.clone(),
                title: serde_json::to_value(&p.title).unwrap_or(Value::Null),
                icon: p.icon.clone(),
                height: p.height,
                when: serde_json::to_value(&p.when).unwrap_or(Value::Null),
            });
        }
    };
    add("issuePanel", &c.issue_panels);
    add("projectPage", &c.project_pages);
    add("userPage", &c.user_pages);
    if admin {
        add("adminPage", &c.admin_pages);
    }
    out
}

/// Every enabled app's pages, for the places that show them. Administration pages only for administrators.
#[utoipa::path(get, operation_id = "listAppContributions", path = "/apps/contributions", tag = "extensions",
    responses((status = 200, body = Vec<ContributionOut>)), security(("bearer" = [])))]
async fn contributions(
    State(s): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<Vec<ContributionOut>>> {
    let admin = require_admin(&s, &user).await.is_ok();
    let rows: Vec<Row> = sqlx::query_as(ENABLED_ALL).fetch_all(&s.db).await?;
    let mut out = Vec::new();
    for r in rows {
        let i = parse(r)?;
        // Pages need the scope; the install checks that the manifest asks for it.
        if !i.granted("ui:contribute") {
            continue;
        }
        let pages = pages_of(&i.manifest, admin);
        let actions = actions_of(&i.manifest);
        if pages.is_empty() && actions.is_empty() {
            continue;
        }
        out.push(ContributionOut {
            installation_id: i.id,
            ext_id: i.ext_id,
            name: i.manifest.name.clone(),
            version: i.manifest.version.clone(),
            scopes: i.scopes,
            runtime: format!("{:?}", i.manifest.runtime.kind).to_lowercase(),
            pages,
            actions,
        });
    }
    Ok(Json(out))
}

#[derive(Deserialize, ToSchema)]
pub struct UiTokenIn {
    /// `issuePanel`, `issueAction`, `projectPage`, `adminPage` or `userPage`
    pub kind: String,
    pub page_id: String,
}

#[derive(Serialize, ToSchema)]
pub struct UiTokenOut {
    /// Where to frame the page from, on this server.
    pub src: String,
    pub expires_at: DateTime<Utc>,
    pub height: Option<u32>,
}

/// The address a page is framed from. The page is named by kind and id and found in the manifest:
/// nothing the caller sends becomes a path.
#[utoipa::path(post, operation_id = "createAppPageAddress", path = "/apps/{id}/ui-token", tag = "extensions",
    params(("id" = Uuid, Path)), request_body = UiTokenIn,
    responses((status = 200, body = UiTokenOut), (status = 404)), security(("bearer" = [])))]
async fn ui_token(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(input): Json<UiTokenIn>,
) -> ApiResult<Json<UiTokenOut>> {
    user.require_session()?;
    let i = enabled(&s, id).await?;
    i.need("ui:contribute")?;
    let c = i.manifest.contributes.as_ref().ok_or(ApiError::NotFound)?;
    if input.kind == "issueAction" {
        let action = c
            .issue_actions
            .iter()
            .flatten()
            .find(|a| a.id == input.page_id)
            .ok_or(ApiError::NotFound)?;
        let entry = action.entry.as_ref().ok_or(ApiError::NotFound)?;
        let now = Utc::now();
        let expires = now.timestamp() + pages::TOKEN_SECONDS;
        let token = pages::mint(&s.config.jwt_secret, i.id, i.package_id, expires);
        return Ok(Json(UiTokenOut {
            src: format!("/api/v1/apps/{}/ui/{token}/{entry}", i.id),
            expires_at: DateTime::from_timestamp(expires, 0).unwrap_or(now),
            height: None,
        }));
    }
    let list = match input.kind.as_str() {
        "issuePanel" => &c.issue_panels,
        "projectPage" => &c.project_pages,
        "userPage" => &c.user_pages,
        "adminPage" => {
            require_admin(&s, &user).await?;
            &c.admin_pages
        }
        _ => return Err(ApiError::NotFound),
    };
    let page = list
        .iter()
        .flatten()
        .find(|p| p.id == input.page_id)
        .ok_or(ApiError::NotFound)?;
    let now = Utc::now();
    let expires = now.timestamp() + pages::TOKEN_SECONDS;
    let token = pages::mint(&s.config.jwt_secret, i.id, i.package_id, expires);
    Ok(Json(UiTokenOut {
        src: format!("/api/v1/apps/{}/ui/{token}/{}", i.id, page.entry),
        expires_at: DateTime::from_timestamp(expires, 0).unwrap_or(now),
        height: page.height,
    }))
}

/// A file of an app's page. No bearer token (a frame cannot send one): the signed address is the
/// credential, and it is checked again against the database on every request.
async fn serve_page(
    State(s): State<AppState>,
    Path((id, token, path)): Path<(Uuid, String, String)>,
) -> ApiResult<Response<Body>> {
    let (t_inst, t_pkg) = pages::verify(&s.config.jwt_secret, &token, Utc::now().timestamp())
        .ok_or(ApiError::NotFound)?;
    if t_inst != id || !valid_path(&path) {
        return Err(ApiError::NotFound);
    }
    let i = enabled(&s, id).await?;
    if i.package_id != t_pkg || !i.granted("ui:contribute") {
        return Err(ApiError::NotFound);
    }
    let key = i
        .storage_key
        .parse::<Uuid>()
        .map_err(|e| ApiError::Internal(Box::new(e)))?;
    let files = pages::files(&i.sha256, s.storage.get(key)).await?;
    let (kind, bytes) = files.get(&path).ok_or(ApiError::NotFound)?;
    let mut resp = Response::new(Body::from(bytes.clone()));
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(PAGE_CSP),
    );
    // A page in an opaque origin needs this to load its own module scripts.
    h.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=60"),
    );
    *resp.status_mut() = StatusCode::OK;
    resp.extensions_mut().insert(AllowFraming);
    Ok(resp)
}

// ---- storage -------------------------------------------------------------------------------------

/// `user` (only this person's values) or `app` (shared by everyone who uses the app).
fn scope_of(scope: &str) -> ApiResult<&'static str> {
    match scope {
        "user" => Ok("user"),
        "app" => Ok("app"),
        _ => Err(ApiError::BadRequest("scope must be user or app".into())),
    }
}

fn check_key(key: &str) -> ApiResult<()> {
    if pages::valid_key(key) {
        Ok(())
    } else {
        Err(ApiError::BadRequest(
            "key must be 1 to 128 characters of A-Za-z0-9._:/-".into(),
        ))
    }
}

/// Everything a storage call starts with: the app is enabled and may keep data.
async fn storage_app(s: &AppState, user: &AuthUser, id: Uuid) -> ApiResult<Installation> {
    user.require_session()?;
    let i = enabled(s, id).await?;
    i.need("storage:own")?;
    Ok(i)
}

fn quota_bytes(i: &Installation) -> i64 {
    i.manifest
        .storage
        .as_ref()
        .and_then(|st| st.quota_ki_b)
        .map_or(DEFAULT_QUOTA_KIB, i64::from)
        * 1024
}

/// Writes of one app are taken one after the other, so the quota and the version check cannot be
/// beaten by two requests at once.
async fn lock_app(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>, ext_id: &str) -> ApiResult<()> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 44))")
        .bind(ext_id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

fn owner(scope: &str, user: &AuthUser) -> Option<Uuid> {
    (scope == "user").then_some(user.id)
}

const FIND: &str = "SELECT version, size FROM extension_storage
    WHERE ext_id = $1 AND scope = $2 AND user_id IS NOT DISTINCT FROM $3 AND key = $4";

#[derive(Deserialize, ToSchema)]
pub struct StorageKeyIn {
    pub key: String,
    /// `user` or `app`
    pub scope: String,
}

#[derive(Serialize, ToSchema)]
pub struct StorageGetOut {
    pub found: bool,
    #[schema(value_type = Object)]
    pub value: Value,
    pub version: i64,
}

#[utoipa::path(post, operation_id = "getAppStorage", path = "/apps/{id}/storage/get", tag = "extensions",
    params(("id" = Uuid, Path)), request_body = StorageKeyIn,
    responses((status = 200, body = StorageGetOut), (status = 404)), security(("bearer" = [])))]
async fn storage_get(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(input): Json<StorageKeyIn>,
) -> ApiResult<Json<StorageGetOut>> {
    let i = storage_app(&s, &user, id).await?;
    check_key(&input.key)?;
    let scope = scope_of(&input.scope)?;
    let row: Option<(Value, i64)> = sqlx::query_as(
        "SELECT value, version FROM extension_storage
         WHERE ext_id = $1 AND scope = $2 AND user_id IS NOT DISTINCT FROM $3 AND key = $4",
    )
    .bind(&i.ext_id)
    .bind(scope)
    .bind(owner(scope, &user))
    .bind(&input.key)
    .fetch_optional(&s.db)
    .await?;
    Ok(Json(match row {
        Some((value, version)) => StorageGetOut {
            found: true,
            value,
            version,
        },
        None => StorageGetOut {
            found: false,
            value: Value::Null,
            version: 0,
        },
    }))
}

#[derive(Deserialize, ToSchema)]
pub struct StorageSetIn {
    pub key: String,
    /// `user` or `app`
    pub scope: String,
    #[schema(value_type = Object)]
    pub value: Value,
    /// Only write if the stored version is this (0: only if there is none yet).
    pub if_version: Option<i64>,
}

#[derive(Serialize, ToSchema)]
pub struct StorageSetOut {
    pub version: i64,
}

#[utoipa::path(post, operation_id = "setAppStorage", path = "/apps/{id}/storage/set", tag = "extensions",
    params(("id" = Uuid, Path)), request_body = StorageSetIn,
    responses((status = 200, body = StorageSetOut), (status = 400), (status = 409)), security(("bearer" = [])))]
async fn storage_set(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(input): Json<StorageSetIn>,
) -> ApiResult<Json<StorageSetOut>> {
    let i = storage_app(&s, &user, id).await?;
    check_key(&input.key)?;
    let scope = scope_of(&input.scope)?;
    let encoded =
        serde_json::to_vec(&input.value).map_err(|e| ApiError::BadRequest(e.to_string()))?;
    if encoded.len() > MAX_VALUE_BYTES {
        return Err(ApiError::BadRequest(
            "too_large: a value is at most 64 KiB".into(),
        ));
    }
    let size = (encoded.len() + input.key.len()) as i64;
    let owner = owner(scope, &user);

    let mut tx = s.db.begin().await?;
    lock_app(&mut tx, &i.ext_id).await?;
    let current: Option<(i64, i32)> = sqlx::query_as(FIND)
        .bind(&i.ext_id)
        .bind(scope)
        .bind(owner)
        .bind(&input.key)
        .fetch_optional(&mut *tx)
        .await?;
    let (version, old_size) = current.map_or((0, 0), |(v, sz)| (v, i64::from(sz)));
    if input.if_version.is_some_and(|v| v != version) {
        return Err(ApiError::Conflict);
    }
    let (used,): (Option<i64>,) =
        sqlx::query_as("SELECT sum(size)::bigint FROM extension_storage WHERE ext_id = $1")
            .bind(&i.ext_id)
            .fetch_one(&mut *tx)
            .await?;
    if used.unwrap_or(0) - old_size + size > quota_bytes(&i) {
        return Err(ApiError::BadRequest(
            "quota_exceeded: the app's storage is full".into(),
        ));
    }
    let next = version + 1;
    if version == 0 {
        sqlx::query(
            "INSERT INTO extension_storage (ext_id, scope, user_id, key, value, size, version) VALUES ($1,$2,$3,$4,$5,$6,1)",
        )
        .bind(&i.ext_id)
        .bind(scope)
        .bind(owner)
        .bind(&input.key)
        .bind(&input.value)
        .bind(size as i32)
        .execute(&mut *tx)
        .await?;
    } else {
        sqlx::query(
            "UPDATE extension_storage SET value = $5, size = $6, version = $7, updated_at = now()
             WHERE ext_id = $1 AND scope = $2 AND user_id IS NOT DISTINCT FROM $3 AND key = $4",
        )
        .bind(&i.ext_id)
        .bind(scope)
        .bind(owner)
        .bind(&input.key)
        .bind(&input.value)
        .bind(size as i32)
        .bind(next)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(Json(StorageSetOut { version: next }))
}

#[derive(Deserialize, ToSchema)]
pub struct StorageDeleteIn {
    pub key: String,
    /// `user` or `app`
    pub scope: String,
    pub if_version: Option<i64>,
}

#[utoipa::path(post, operation_id = "deleteAppStorage", path = "/apps/{id}/storage/delete", tag = "extensions",
    params(("id" = Uuid, Path)), request_body = StorageDeleteIn,
    responses((status = 200, body = OkOut), (status = 409)), security(("bearer" = [])))]
async fn storage_delete(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(input): Json<StorageDeleteIn>,
) -> ApiResult<Json<OkOut>> {
    let i = storage_app(&s, &user, id).await?;
    check_key(&input.key)?;
    let scope = scope_of(&input.scope)?;
    let owner = owner(scope, &user);
    let mut tx = s.db.begin().await?;
    lock_app(&mut tx, &i.ext_id).await?;
    let current: Option<(i64, i32)> = sqlx::query_as(FIND)
        .bind(&i.ext_id)
        .bind(scope)
        .bind(owner)
        .bind(&input.key)
        .fetch_optional(&mut *tx)
        .await?;
    if let (Some(want), Some((have, _))) = (input.if_version, current) {
        if want != have {
            return Err(ApiError::Conflict);
        }
    } else if input.if_version.is_some_and(|v| v != 0) && current.is_none() {
        return Err(ApiError::Conflict);
    }
    sqlx::query(
        "DELETE FROM extension_storage WHERE ext_id = $1 AND scope = $2 AND user_id IS NOT DISTINCT FROM $3 AND key = $4",
    )
    .bind(&i.ext_id)
    .bind(scope)
    .bind(owner)
    .bind(&input.key)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(OkOut { ok: true }))
}

#[derive(Deserialize, ToSchema)]
pub struct StorageListIn {
    /// `user` or `app`
    pub scope: String,
    pub prefix: Option<String>,
    /// At most 100.
    pub limit: Option<i64>,
    /// What the last answer returned as `cursor`.
    pub cursor: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct StorageListOut {
    pub keys: Vec<String>,
    pub cursor: Option<String>,
}

#[utoipa::path(post, operation_id = "listAppStorage", path = "/apps/{id}/storage/list", tag = "extensions",
    params(("id" = Uuid, Path)), request_body = StorageListIn,
    responses((status = 200, body = StorageListOut)), security(("bearer" = [])))]
async fn storage_list(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(input): Json<StorageListIn>,
) -> ApiResult<Json<StorageListOut>> {
    let i = storage_app(&s, &user, id).await?;
    let scope = scope_of(&input.scope)?;
    let limit = input.limit.unwrap_or(100).clamp(1, 100);
    let prefix = input.prefix.unwrap_or_default();
    if prefix.len() > 128 {
        return Err(ApiError::BadRequest("prefix is too long".into()));
    }
    let mut keys: Vec<(String,)> = sqlx::query_as(
        "SELECT key FROM extension_storage
         WHERE ext_id = $1 AND scope = $2 AND user_id IS NOT DISTINCT FROM $3
           AND starts_with(key, $4) AND ($5::text IS NULL OR key > $5)
         ORDER BY key LIMIT $6",
    )
    .bind(&i.ext_id)
    .bind(scope)
    .bind(owner(scope, &user))
    .bind(&prefix)
    .bind(input.cursor.as_deref())
    .bind(limit + 1)
    .fetch_all(&s.db)
    .await?;
    let more = keys.len() as i64 > limit;
    keys.truncate(limit as usize);
    let cursor = more.then(|| keys.last().map(|k| k.0.clone())).flatten();
    Ok(Json(StorageListOut {
        keys: keys.into_iter().map(|k| k.0).collect(),
        cursor,
    }))
}

// ---- calls to work's own API, for a person ---------------------------------------------------------

/// What one call may carry and what its answer may be.
const API_BODY_BYTES: usize = 1024 * 1024;

#[derive(Deserialize, ToSchema)]
pub struct AppApiIn {
    /// `GET`, `POST`, `PUT` or `PATCH`
    pub method: String,
    /// Relative to `/api/v1`, for example `/issues/WORK-12`. Only the operations that carry
    /// `x-work-scope` in the API description are reachable.
    pub path: String,
    #[schema(value_type = Object)]
    pub query: Option<BTreeMap<String, Value>>,
    #[schema(value_type = Object)]
    pub body: Option<Value>,
}

#[derive(Serialize, ToSchema)]
pub struct AppApiOut {
    /// What work answered; an error of work arrives here as well, not as an error of this route.
    pub status: u16,
    #[schema(value_type = Object)]
    pub body: Value,
}

/// Calls work's API as the signed-in person, narrowed to what the administrator granted the app. The
/// operation must be listed (`x-work-scope`) and the app must hold every scope listed for it; the
/// operation itself then still applies the person's own rights.
#[utoipa::path(post, operation_id = "appApiRequest", path = "/apps/{id}/api", tag = "extensions",
    params(("id" = Uuid, Path)), request_body = AppApiIn,
    responses((status = 200, body = AppApiOut), (status = 400), (status = 403), (status = 404), (status = 429)),
    security(("bearer" = [])))]
async fn app_api(
    State(s): State<AppState>,
    user: AuthUser,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(input): Json<AppApiIn>,
) -> ApiResult<Json<AppApiOut>> {
    // Only a signed-in browser session: a long-lived token must not be lent to an app.
    user.require_session()?;
    let i = enabled(&s, id).await?;
    if !s.api_limiter.check(&format!("app-api:{}", user.id)).await {
        return Err(ApiError::TooManyRequests);
    }
    let method = input.method.to_ascii_uppercase();
    let entry = api_scopes::find(&method, &input.path).map_err(|r| match r {
        Refused::BadPath => ApiError::BadRequest("invalid: the path is not allowed".into()),
        Refused::NotOffered => ApiError::Forbidden,
    })?;
    // The grant is read from the database; the app holds all of them or the call is refused.
    if entry.scopes.iter().any(|sc| !i.granted(sc)) {
        return Err(ApiError::Forbidden);
    }
    if input.body.is_some() && method == "GET" {
        return Err(ApiError::BadRequest("invalid: a GET has no body".into()));
    }

    let mut uri = input.path.clone();
    if let Some(q) = &input.query {
        let mut ser = url::form_urlencoded::Serializer::new(String::new());
        for (k, v) in q {
            if k.is_empty() || k.len() > 100 {
                return Err(ApiError::BadRequest("invalid: a query name".into()));
            }
            match v {
                Value::String(t) if t.len() <= 2000 => ser.append_pair(k, t),
                Value::Number(n) => ser.append_pair(k, &n.to_string()),
                Value::Bool(b) => ser.append_pair(k, &b.to_string()),
                _ => return Err(ApiError::BadRequest("invalid: a query value".into())),
            };
        }
        let q = ser.finish();
        if !q.is_empty() {
            uri = format!("{uri}?{q}");
        }
    }
    let payload = match &input.body {
        Some(b) => {
            let bytes = serde_json::to_vec(b).map_err(|e| ApiError::BadRequest(e.to_string()))?;
            if bytes.len() > API_BODY_BYTES {
                return Err(ApiError::BadRequest(
                    "too_large: a body is at most 1 MiB".into(),
                ));
            }
            bytes
        }
        None => Vec::new(),
    };

    // Changes are written down before they happen: which app, for which person, doing what. Questions
    // are not, or a polling panel would fill the log.
    if !api_scopes::only_asks(entry) {
        audit(
            &s,
            user.id,
            "extension.api",
            Some(i.ext_id.clone()),
            json!({"app": i.ext_id, "version": i.manifest.version, "method": method, "path": input.path}),
        )
        .await?;
    }

    let router = s
        .api_router
        .get()
        .cloned()
        .ok_or_else(|| ApiError::Internal(Box::new(std::io::Error::other("no router"))))?
        .with_state(s.clone());
    let mut req = Request::builder().method(method.as_str()).uri(&uri);
    // The person's own session, nothing else of the incoming request.
    if let Some(a) = headers.get(header::AUTHORIZATION) {
        req = req.header(header::AUTHORIZATION, a);
    }
    for v in headers.get_all("x-forwarded-for") {
        req = req.header("x-forwarded-for", v);
    }
    if input.body.is_some() {
        req = req.header(header::CONTENT_TYPE, "application/json");
    }
    let mut req = req
        .body(Body::from(payload))
        .map_err(|e| ApiError::Internal(Box::new(e)))?;
    req.extensions_mut().insert(ConnectInfo(peer));
    // The router cannot fail: its errors are answers.
    let resp = router.oneshot(req).await.unwrap_or_else(|e| match e {});
    let status = resp.status().as_u16();
    let bytes = axum::body::to_bytes(resp.into_body(), API_BODY_BYTES)
        .await
        .map_err(|_| ApiError::BadRequest("too_large: the answer is over 1 MiB".into()))?;
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()))
    };
    Ok(Json(AppApiOut { status, body }))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::services::extensions::testkit::manifest;

    #[test]
    fn only_actions_with_a_page_are_offered() {
        let mut m = manifest("com.example.tool", "1.0.0");
        m["contributes"]["issueActions"] = json!([
            {"id": "log", "title": "Log time", "entry": "ui/p.html"},
            {"id": "plain", "title": "No page"}
        ]);
        let m = Manifest::parse(m.to_string().as_bytes()).unwrap();
        let a = actions_of(&m);
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].id, "log");
    }
}
