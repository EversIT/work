//! Apps (extensions) in the administration: the repositories an instance reads, what they offer, and
//! what is installed. Instance administrators only, with a real session (an API token cannot install
//! an app); every change is in the audit log.
//!
//! Installing takes two steps so that the administrator agrees to what is really installed:
//! `prepare` downloads and verifies a release and shows its scopes, `install` names that package by its
//! hash and the scopes agreed to, and fails if either differs from the package.

use axum::{
    extract::{Path, Query, State},
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use utoipa::{IntoParams, ToSchema};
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
        index::Release,
        lifecycle::{self, Outcome, Which},
        manifest::{compatible, Manifest},
        repo::{self, api_error, PinnedKey, RepoRow},
    },
    state::AppState,
};

const REPO_LIST: &str = "SELECT id, url, name, description, maintainer, keys, pending_keys, status, last_error, index, fetched_at, enabled FROM extension_repositories ORDER BY lower(name)";
const REPO_AVAILABLE: &str = "SELECT id, url, name, description, maintainer, keys, pending_keys, status, last_error, index, fetched_at, enabled FROM extension_repositories WHERE enabled AND status = 'ok' ORDER BY lower(name)";

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_repositories, add_repository))
        .routes(routes!(preview_repository))
        .routes(routes!(delete_repository))
        .routes(routes!(refresh_repository))
        .routes(routes!(confirm_repository_keys))
        .routes(routes!(set_repository_enabled))
        .routes(routes!(catalog))
        .routes(routes!(list_apps))
        .routes(routes!(prepare_app))
        .routes(routes!(install_app))
        .routes(routes!(set_app_enabled))
        .routes(routes!(uninstall_app))
        .routes(routes!(list_leftovers, delete_leftovers))
}

// ---- repositories ------------------------------------------------------------------------------

#[derive(Serialize, ToSchema)]
pub struct KeyOut {
    pub id: String,
    /// Compare this with what the repository's maintainer publishes elsewhere.
    pub fingerprint: String,
}

impl From<&PinnedKey> for KeyOut {
    fn from(k: &PinnedKey) -> Self {
        KeyOut {
            id: k.id.clone(),
            fingerprint: k.fingerprint.clone(),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct RepositoryOut {
    pub id: Uuid,
    pub url: String,
    pub name: String,
    pub description: String,
    #[schema(value_type = Object)]
    pub maintainer: Value,
    /// Keys an administrator confirmed; releases are checked against these.
    pub keys: Vec<KeyOut>,
    /// Keys the repository offers now that wait for confirmation. While there are any, nothing is
    /// installed from this repository.
    pub pending_keys: Vec<KeyOut>,
    /// `ok`, `key_changed` or `error`
    pub status: String,
    pub last_error: Option<String>,
    pub fetched_at: DateTime<Utc>,
    pub enabled: bool,
    pub app_count: usize,
}

impl From<RepoRow> for RepositoryOut {
    fn from(r: RepoRow) -> Self {
        RepositoryOut {
            id: r.id,
            url: r.url,
            name: r.name,
            description: r.description,
            maintainer: r.maintainer,
            keys: r.keys.iter().map(KeyOut::from).collect(),
            pending_keys: r
                .pending_keys
                .iter()
                .flat_map(|k| k.iter())
                .map(KeyOut::from)
                .collect(),
            status: r.status,
            last_error: r.last_error,
            fetched_at: r.fetched_at,
            enabled: r.enabled,
            app_count: r.index.extensions.len(),
        }
    }
}

#[utoipa::path(get, operation_id = "listExtensionRepositories", path = "/admin/extensions/repositories",
    tag = "extensions", responses((status = 200, body = Vec<RepositoryOut>), (status = 404)),
    security(("bearer" = [])))]
async fn list_repositories(
    State(s): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<Vec<RepositoryOut>>> {
    require_admin(&s, &user).await?;
    let rows: Vec<RepoRow> = sqlx::query_as(REPO_LIST).fetch_all(&s.db).await?;
    Ok(Json(rows.into_iter().map(Into::into).collect()))
}

#[derive(Deserialize, ToSchema)]
pub struct PreviewIn {
    /// The address of `repository.json`, or of the folder that holds it.
    pub url: String,
}

#[derive(Serialize, ToSchema)]
pub struct PreviewApp {
    pub id: String,
    pub name: String,
    pub summary: String,
}

#[derive(Serialize, ToSchema)]
pub struct PreviewOut {
    pub url: String,
    pub name: String,
    pub description: String,
    #[schema(value_type = Object)]
    pub maintainer: Value,
    /// What you would trust by adding it. Show these to the person who adds the repository.
    pub keys: Vec<KeyOut>,
    pub apps: Vec<PreviewApp>,
    pub already_added: bool,
}

/// Reads a repository without keeping anything.
#[utoipa::path(post, operation_id = "previewExtensionRepository", path = "/admin/extensions/repositories/preview",
    tag = "extensions", request_body = PreviewIn,
    responses((status = 200, body = PreviewOut), (status = 400), (status = 502), (status = 404)),
    security(("bearer" = [])))]
async fn preview_repository(
    State(s): State<AppState>,
    user: AuthUser,
    Json(b): Json<PreviewIn>,
) -> ApiResult<Json<PreviewOut>> {
    require_admin(&s, &user).await?;
    let p = repo::preview(&s, &b.url).await.map_err(api_error)?;
    let exists: Option<(i32,)> =
        sqlx::query_as("SELECT 1 FROM extension_repositories WHERE url = $1")
            .bind(p.url.as_str())
            .fetch_optional(&s.db)
            .await?;
    Ok(Json(PreviewOut {
        url: p.url.to_string(),
        name: p.index.name.clone(),
        description: p.index.description.clone().unwrap_or_default(),
        maintainer: serde_json::to_value(&p.index.maintainer).unwrap_or(Value::Null),
        keys: p.keys.iter().map(KeyOut::from).collect(),
        apps: p
            .index
            .extensions
            .iter()
            .map(|e| PreviewApp {
                id: e.id.clone(),
                name: e.name.clone(),
                summary: e.summary.clone(),
            })
            .collect(),
        already_added: exists.is_some(),
    }))
}

#[derive(Deserialize, ToSchema)]
pub struct AddRepositoryIn {
    pub url: String,
    /// The fingerprints of **all** keys the preview showed, as the administrator confirmed them.
    pub confirmed_fingerprints: Vec<String>,
}

#[utoipa::path(post, operation_id = "addExtensionRepository", path = "/admin/extensions/repositories",
    tag = "extensions", request_body = AddRepositoryIn,
    responses((status = 200, body = RepositoryOut), (status = 400), (status = 409), (status = 502), (status = 404)),
    security(("bearer" = [])))]
async fn add_repository(
    State(s): State<AppState>,
    user: AuthUser,
    Json(b): Json<AddRepositoryIn>,
) -> ApiResult<Json<RepositoryOut>> {
    require_admin(&s, &user).await?;
    let row = repo::add(&s, user.id, &b.url, &b.confirmed_fingerprints).await?;
    audit(
        &s,
        user.id,
        "extension.repository.add",
        Some(row.url.clone()),
        json!({"keys": row.keys.iter().map(|k| &k.fingerprint).collect::<Vec<_>>()}),
    )
    .await?;
    Ok(Json(row.into()))
}

#[utoipa::path(delete, operation_id = "deleteExtensionRepository", path = "/admin/extensions/repositories/{id}",
    tag = "extensions", params(("id" = Uuid, Path)),
    responses((status = 200, body = OkOut), (status = 404)), security(("bearer" = [])))]
async fn delete_repository(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    require_admin(&s, &user).await?;
    let row = repo::load(&s, id).await?;
    // Installed apps keep running; they just have no source to update from.
    sqlx::query("DELETE FROM extension_repositories WHERE id = $1")
        .bind(id)
        .execute(&s.db)
        .await?;
    audit(
        &s,
        user.id,
        "extension.repository.delete",
        Some(row.url),
        json!({}),
    )
    .await?;
    Ok(Json(OkOut { ok: true }))
}

#[utoipa::path(post, operation_id = "refreshExtensionRepository", path = "/admin/extensions/repositories/{id}/refresh",
    tag = "extensions", params(("id" = Uuid, Path)),
    responses((status = 200, body = RepositoryOut), (status = 404)), security(("bearer" = [])))]
async fn refresh_repository(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<RepositoryOut>> {
    require_admin(&s, &user).await?;
    let row = repo::refresh(&s, id).await?;
    Ok(Json(row.into()))
}

#[derive(Deserialize, ToSchema)]
pub struct ConfirmKeysIn {
    /// The fingerprints of every key listed under `pending_keys`.
    pub fingerprints: Vec<String>,
}

#[utoipa::path(post, operation_id = "confirmExtensionRepositoryKeys", path = "/admin/extensions/repositories/{id}/keys",
    tag = "extensions", params(("id" = Uuid, Path)), request_body = ConfirmKeysIn,
    responses((status = 200, body = RepositoryOut), (status = 400), (status = 404)), security(("bearer" = [])))]
async fn confirm_repository_keys(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<ConfirmKeysIn>,
) -> ApiResult<Json<RepositoryOut>> {
    require_admin(&s, &user).await?;
    let row = repo::confirm_keys(&s, id, &b.fingerprints).await?;
    audit(
        &s,
        user.id,
        "extension.repository.keys",
        Some(row.url.clone()),
        json!({"keys": row.keys.iter().map(|k| &k.fingerprint).collect::<Vec<_>>()}),
    )
    .await?;
    Ok(Json(row.into()))
}

#[derive(Deserialize, ToSchema)]
pub struct EnabledIn {
    pub enabled: bool,
}

#[utoipa::path(put, operation_id = "setExtensionRepositoryEnabled", path = "/admin/extensions/repositories/{id}/enabled",
    tag = "extensions", params(("id" = Uuid, Path)), request_body = EnabledIn,
    responses((status = 200, body = OkOut), (status = 404)), security(("bearer" = [])))]
async fn set_repository_enabled(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<EnabledIn>,
) -> ApiResult<Json<OkOut>> {
    require_admin(&s, &user).await?;
    let done = sqlx::query("UPDATE extension_repositories SET enabled = $2 WHERE id = $1")
        .bind(id)
        .bind(b.enabled)
        .execute(&s.db)
        .await?;
    if done.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    audit(
        &s,
        user.id,
        "extension.repository.enabled",
        Some(id.to_string()),
        json!({"enabled": b.enabled}),
    )
    .await?;
    Ok(Json(OkOut { ok: true }))
}

// ---- catalog and installed apps ----------------------------------------------------------------

#[derive(Serialize, ToSchema)]
pub struct CatalogItem {
    pub repository_id: Uuid,
    pub repository_name: String,
    pub id: String,
    pub name: String,
    pub summary: String,
    /// The app has an icon: `/admin/extensions/catalog/{repository_id}/{id}/media/icon`.
    pub has_icon: bool,
    pub categories: Vec<String>,
    /// The release that would be installed: the newest stable one that fits this version of work.
    pub version: Option<String>,
    pub installed_version: Option<String>,
    /// Installed from this repository and a newer release is on offer.
    pub update_available: bool,
    /// Installed, but from another source: it cannot be installed from here.
    pub installed_elsewhere: bool,
}

/// What the repositories offer, from the indices read last. Nothing is fetched.
#[utoipa::path(get, operation_id = "extensionCatalog", path = "/admin/extensions/catalog", tag = "extensions",
    responses((status = 200, body = Vec<CatalogItem>), (status = 404)), security(("bearer" = [])))]
async fn catalog(State(s): State<AppState>, user: AuthUser) -> ApiResult<Json<Vec<CatalogItem>>> {
    require_admin(&s, &user).await?;
    let repos: Vec<RepoRow> = sqlx::query_as(REPO_AVAILABLE).fetch_all(&s.db).await?;
    let have: Vec<(String, Option<Uuid>, String)> = sqlx::query_as(
        "SELECT i.ext_id, i.repository_id, p.version FROM extension_installations i JOIN extension_packages p ON p.id = i.package_id",
    )
    .fetch_all(&s.db)
    .await?;
    let running = &s.config.version;
    let fits = |r: &Release| {
        r.compatibility
            .as_deref()
            .is_none_or(|c| compatible(c, running).unwrap_or(false))
    };
    let mut out = Vec::new();
    for r in &repos {
        for e in &r.index.extensions {
            let pick = e.pick(None, fits);
            let installed = have.iter().find(|(id, _, _)| *id == e.id);
            let newer = |a: &str, b: &str| matches!((semver::Version::parse(a), semver::Version::parse(b)), (Ok(a), Ok(b)) if a > b);
            out.push(CatalogItem {
                repository_id: r.id,
                repository_name: r.name.clone(),
                id: e.id.clone(),
                name: e.name.clone(),
                summary: e.summary.clone(),
                has_icon: e.icon.is_some(),
                categories: e.categories.clone().unwrap_or_default(),
                version: pick.map(|p| p.version.clone()),
                installed_version: installed.map(|(_, _, v)| v.clone()),
                update_available: installed.is_some_and(|(_, repo, v)| {
                    *repo == Some(r.id) && pick.is_some_and(|p| newer(&p.version, v))
                }),
                installed_elsewhere: installed.is_some_and(|(_, repo, _)| *repo != Some(r.id)),
            });
        }
    }
    Ok(Json(out))
}

#[derive(Serialize, ToSchema)]
pub struct ScopeOut {
    pub scope: String,
    /// The reason the app gives: a text, or texts by language.
    #[schema(value_type = Object)]
    pub reason: Value,
}

#[derive(Serialize, ToSchema)]
pub struct AppOut {
    /// The installation.
    pub id: Uuid,
    pub ext_id: String,
    pub name: String,
    #[schema(value_type = Object)]
    pub description: Value,
    pub version: String,
    /// `enabled`, `disabled` or `revoked` (its repository withdrew the package)
    pub status: String,
    pub repository_id: Option<Uuid>,
    /// The repository it came from, by name.
    pub source: String,
    pub runtime: String,
    /// The app has something to set up: settings an administrator can fill in (secrets among them), or a
    /// setup call (`installed`) to connect it.
    pub has_settings: bool,
    pub scopes: Vec<ScopeOut>,
    pub egress: Vec<String>,
    pub installed_at: DateTime<Utc>,
    /// What the uninstall dialog offers first: `ask` (the administrator has to choose), `delete` or `keep`.
    pub data_on_uninstall: String,
    /// What the app keeps in work's storage: entries and bytes. Removing the app keeps them unless the
    /// administrator says to delete them.
    pub stored_entries: i64,
    pub stored_bytes: i64,
    /// The app is told when it is removed, so it can clean up data of its own.
    pub tells_on_uninstall: bool,
    /// Secrets whose expiry has passed: the app is not given them any more until a new one is put in.
    pub secrets_expired: Vec<String>,
    /// Secrets that expire within 14 days.
    pub secrets_expiring: Vec<String>,
    /// The package has an icon: `/admin/extensions/apps/{id}/media/icon`.
    pub has_icon: bool,
}

#[derive(sqlx::FromRow)]
struct AppRow {
    id: Uuid,
    ext_id: String,
    status: String,
    repository_id: Option<Uuid>,
    granted_egress: Value,
    installed_at: DateTime<Utc>,
    version: String,
    manifest: Value,
    source_label: String,
    stored_entries: i64,
    stored_bytes: i64,
    secret_expires: Value,
}

/// Keys of secrets whose expiry is at or before `by`.
fn due(stored: &Value, by: DateTime<Utc>) -> Vec<String> {
    super::extension_runtime::expiries(stored)
        .into_iter()
        .filter(|(_, t)| *t <= by)
        .map(|(k, _)| k)
        .collect()
}

fn app_out(r: AppRow) -> ApiResult<AppOut> {
    let m = Manifest::parse(
        &serde_json::to_vec(&r.manifest).map_err(|e| ApiError::Internal(Box::new(e)))?,
    )
    .map_err(api_error)?;
    Ok(AppOut {
        id: r.id,
        ext_id: r.ext_id,
        name: m.name.clone(),
        description: serde_json::to_value(&m.description).unwrap_or(Value::Null),
        version: r.version,
        status: r.status,
        repository_id: r.repository_id,
        source: r.source_label,
        runtime: serde_json::to_value(m.runtime.kind)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default(),
        has_settings: m.settings.as_ref().is_some_and(|s| !s.is_empty())
            || m.declares_lifecycle("installed"),
        scopes: m
            .scopes
            .iter()
            .flatten()
            .map(|g| ScopeOut {
                scope: g.scope.as_str(),
                reason: serde_json::to_value(&g.reason).unwrap_or(Value::Null),
            })
            .collect(),
        egress: serde_json::from_value(r.granted_egress).unwrap_or_default(),
        installed_at: r.installed_at,
        data_on_uninstall: m
            .data_on_uninstall
            .clone()
            .unwrap_or_else(|| "ask".to_owned()),
        stored_entries: r.stored_entries,
        stored_bytes: r.stored_bytes,
        tells_on_uninstall: m.declares_lifecycle("uninstalled"),
        secrets_expired: due(&r.secret_expires, Utc::now()),
        secrets_expiring: due(&r.secret_expires, Utc::now() + chrono::Duration::days(14))
            .into_iter()
            .filter(|k| !due(&r.secret_expires, Utc::now()).contains(k))
            .collect(),
        has_icon: m.icon.is_some(),
    })
}

const APP_LIST: &str = "SELECT i.id, i.ext_id, i.status, i.repository_id, i.granted_egress, i.installed_at, p.version, p.manifest, p.source_label, i.secret_expires,
          (SELECT count(*) FROM extension_storage st WHERE st.ext_id = i.ext_id) AS stored_entries,
          (SELECT coalesce(sum(size), 0)::bigint FROM extension_storage st WHERE st.ext_id = i.ext_id) AS stored_bytes
   FROM extension_installations i JOIN extension_packages p ON p.id = i.package_id ORDER BY lower(p.manifest->>'name')";
const APP_BY_ID: &str = "SELECT i.id, i.ext_id, i.status, i.repository_id, i.granted_egress, i.installed_at, p.version, p.manifest, p.source_label, i.secret_expires,
          (SELECT count(*) FROM extension_storage st WHERE st.ext_id = i.ext_id) AS stored_entries,
          (SELECT coalesce(sum(size), 0)::bigint FROM extension_storage st WHERE st.ext_id = i.ext_id) AS stored_bytes
   FROM extension_installations i JOIN extension_packages p ON p.id = i.package_id WHERE i.id = $1";

#[utoipa::path(get, operation_id = "listExtensionApps", path = "/admin/extensions/apps", tag = "extensions",
    responses((status = 200, body = Vec<AppOut>), (status = 404)), security(("bearer" = [])))]
async fn list_apps(State(s): State<AppState>, user: AuthUser) -> ApiResult<Json<Vec<AppOut>>> {
    require_admin(&s, &user).await?;
    let rows: Vec<AppRow> = sqlx::query_as(APP_LIST).fetch_all(&s.db).await?;
    Ok(Json(
        rows.into_iter().map(app_out).collect::<ApiResult<_>>()?,
    ))
}

// ---- installing --------------------------------------------------------------------------------

#[derive(Deserialize, ToSchema)]
pub struct PrepareIn {
    pub repository_id: Uuid,
    pub ext_id: String,
    /// Default: the newest stable release that fits.
    pub version: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct PreparedOut {
    /// Name this package in `install`; the server installs exactly these bytes.
    pub sha256: String,
    pub ext_id: String,
    pub name: String,
    #[schema(value_type = Object)]
    pub description: Value,
    pub version: String,
    #[schema(value_type = Object)]
    pub author: Value,
    pub license: String,
    pub runtime: String,
    pub size_bytes: i64,
    /// The repository it comes from, and whether this instance's operator reviewed it: never. A
    /// repository is trusted by its keys, not reviewed.
    pub source: String,
    pub scopes: Vec<ScopeOut>,
    /// Scopes the installed version does not have yet; all of them on a first install.
    pub new_scopes: Vec<String>,
    pub egress: Vec<String>,
    pub installed_version: Option<String>,
}

#[utoipa::path(post, operation_id = "prepareExtensionApp", path = "/admin/extensions/apps/prepare", tag = "extensions",
    request_body = PrepareIn,
    responses((status = 200, body = PreparedOut), (status = 400), (status = 404), (status = 502)),
    security(("bearer" = [])))]
async fn prepare_app(
    State(s): State<AppState>,
    user: AuthUser,
    Json(b): Json<PrepareIn>,
) -> ApiResult<Json<PreparedOut>> {
    require_admin(&s, &user).await?;
    let p = repo::prepare(&s, b.repository_id, &b.ext_id, b.version.as_deref()).await?;
    let m = &p.manifest;
    Ok(Json(PreparedOut {
        sha256: p.package.sha256.clone(),
        ext_id: m.id.clone(),
        name: m.name.clone(),
        description: serde_json::to_value(&m.description).unwrap_or(Value::Null),
        version: m.version.clone(),
        author: serde_json::to_value(&m.author).unwrap_or(Value::Null),
        license: m.license.clone(),
        runtime: serde_json::to_value(m.runtime.kind)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default(),
        size_bytes: p.package.size_bytes,
        source: p.repository.name.clone(),
        scopes: m
            .scopes
            .iter()
            .flatten()
            .map(|g| ScopeOut {
                scope: g.scope.as_str(),
                reason: serde_json::to_value(&g.reason).unwrap_or(Value::Null),
            })
            .collect(),
        new_scopes: p.new_scopes.iter().map(|sc| sc.as_str()).collect(),
        egress: m.egress_set().into_iter().collect(),
        installed_version: p.installed_version,
    }))
}

#[derive(Deserialize, ToSchema)]
pub struct InstallIn {
    pub sha256: String,
    /// Every scope the package asks for, exactly as `prepare` listed them.
    pub approved_scopes: Vec<String>,
    pub approved_egress: Vec<String>,
}

#[utoipa::path(post, operation_id = "installExtensionApp", path = "/admin/extensions/apps/install", tag = "extensions",
    request_body = InstallIn,
    responses((status = 200, body = AppOut), (status = 400), (status = 404)), security(("bearer" = [])))]
async fn install_app(
    State(s): State<AppState>,
    user: AuthUser,
    Json(b): Json<InstallIn>,
) -> ApiResult<Json<AppOut>> {
    require_admin(&s, &user).await?;
    let (row, package, previous) = repo::install(
        &s,
        user.id,
        &b.sha256,
        &b.approved_scopes,
        &b.approved_egress,
    )
    .await?;
    let action = if previous.is_some() {
        "extension.update"
    } else {
        "extension.install"
    };
    audit(
        &s,
        user.id,
        action,
        Some(package.ext_id.clone()),
        json!({"version": package.version, "from": previous, "source": package.source_label, "sha256": package.sha256,
               "scopes": b.approved_scopes, "egress": b.approved_egress}),
    )
    .await?;
    let r: AppRow = sqlx::query_as(APP_BY_ID)
        .bind(row.id)
        .fetch_one(&s.db)
        .await?;
    Ok(Json(app_out(r)?))
}

#[utoipa::path(put, operation_id = "setExtensionAppEnabled", path = "/admin/extensions/apps/{id}/enabled", tag = "extensions",
    params(("id" = Uuid, Path)), request_body = EnabledIn,
    responses((status = 200, body = OkOut), (status = 400), (status = 404)), security(("bearer" = [])))]
async fn set_app_enabled(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<EnabledIn>,
) -> ApiResult<Json<OkOut>> {
    require_admin(&s, &user).await?;
    // A revoked app stays off until a package that is not revoked replaces it.
    let to = if b.enabled { "enabled" } else { "disabled" };
    let row: Option<(String, String)> = sqlx::query_as(
        "WITH was AS (SELECT status FROM extension_installations WHERE id = $1)
         UPDATE extension_installations SET status = $2, updated_at = now()
          WHERE id = $1 AND status <> 'revoked' RETURNING ext_id, (SELECT status FROM was)",
    )
    .bind(id)
    .bind(to)
    .fetch_optional(&s.db)
    .await?;
    let (ext_id, was) = row.ok_or(ApiError::NotFound)?;
    // Tell the app, if it asked and the state really changed. It never holds up the switch.
    let told = if was == to {
        Outcome::Skipped("nothing changed")
    } else {
        lifecycle::call(
            &s,
            id,
            if b.enabled {
                Which::Enabled
            } else {
                Which::Disabled
            },
        )
        .await
    };
    audit(
        &s,
        user.id,
        "extension.enabled",
        Some(ext_id),
        json!({"enabled": b.enabled, "lifecycle": told.label()}),
    )
    .await?;
    Ok(Json(OkOut { ok: true }))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct UninstallQuery {
    /// Also delete what the app kept in work's storage (`storage.*`, for everyone who used it). It cannot
    /// be undone. Left out, the data stays and a reinstall finds it again.
    delete_data: Option<bool>,
}

#[utoipa::path(delete, operation_id = "uninstallExtensionApp", path = "/admin/extensions/apps/{id}", tag = "extensions",
    params(("id" = Uuid, Path), UninstallQuery), responses((status = 200, body = OkOut), (status = 404)), security(("bearer" = [])))]
async fn uninstall_app(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Query(q): Query<UninstallQuery>,
) -> ApiResult<Json<OkOut>> {
    require_admin(&s, &user).await?;
    let delete_data = q.delete_data.unwrap_or(false);
    // The app is told before it goes, while its settings and secrets still exist: a module can sign out
    // of an outside service with them, and it learns whether its data is to go too. What comes of it
    // never stops the removal.
    let told = lifecycle::uninstalled(&s, id, delete_data).await;
    let (ext_id, deleted) = repo::uninstall(&s, id, delete_data).await?;
    // How many entries went, never what was in them.
    audit(
        &s,
        user.id,
        "extension.uninstall",
        Some(ext_id),
        json!({"lifecycle": told.label(), "data": if delete_data {"deleted"} else {"kept"}, "deletedEntries": deleted}),
    )
    .await?;
    Ok(Json(OkOut { ok: true }))
}

#[derive(Serialize, ToSchema)]
pub struct AppLeftoverOut {
    /// The id of an app that is no longer installed.
    pub ext_id: String,
    /// Entries it left in work's storage, and their size in bytes.
    pub entries: i64,
    pub bytes: i64,
    pub last_written: DateTime<Utc>,
}

/// What removed apps left in work's storage, because their data was kept when they were removed.
#[utoipa::path(get, operation_id = "listExtensionLeftovers", path = "/admin/extensions/leftovers", tag = "extensions",
    responses((status = 200, body = Vec<AppLeftoverOut>)), security(("bearer" = [])))]
async fn list_leftovers(
    State(s): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<Vec<AppLeftoverOut>>> {
    require_admin(&s, &user).await?;
    Ok(Json(
        repo::leftovers(&s)
            .await?
            .into_iter()
            .map(|(ext_id, entries, bytes, last_written)| AppLeftoverOut {
                ext_id,
                entries,
                bytes,
                last_written,
            })
            .collect(),
    ))
}

/// Deletes what a removed app left behind. An app that is installed keeps its data (404).
#[utoipa::path(delete, operation_id = "deleteExtensionLeftovers", path = "/admin/extensions/leftovers/{ext_id}", tag = "extensions",
    params(("ext_id" = String, Path)), responses((status = 200, body = OkOut), (status = 404)), security(("bearer" = [])))]
async fn delete_leftovers(
    State(s): State<AppState>,
    user: AuthUser,
    Path(ext_id): Path<String>,
) -> ApiResult<Json<OkOut>> {
    require_admin(&s, &user).await?;
    let deleted = repo::delete_leftovers(&s, &ext_id)
        .await?
        .ok_or(ApiError::NotFound)?;
    audit(
        &s,
        user.id,
        "extension.data_delete",
        Some(ext_id),
        json!({"deletedEntries": deleted}),
    )
    .await?;
    Ok(Json(OkOut { ok: true }))
}
