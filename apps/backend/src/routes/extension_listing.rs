//! What the marketplace shows about an app besides its name: a longer description, pictures, versions and
//! links. Before the app is installed it comes from the repository's index; afterwards from the package
//! that is installed, which is signed. Pictures are fetched by work and served by work (a browser never
//! loads an address a repository names), small, checked by their first bytes, and for the index by the
//! hash the index states.

use axum::{
    body::Body,
    extract::{Path, State},
    http::{header, Response},
    Json,
};
use bytes::Bytes;
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use url::Url;
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use super::admin::require_admin;
use crate::{
    error::{ApiError, ApiResult},
    security::auth::AuthUser,
    services::extensions::{
        fetch::{self, Rules},
        index::Index,
        manifest::{compatible, Manifest, Text, MAX_IMAGE_BYTES},
        media, package,
        repo::{api_error, RepoRow},
        sign::sha256_hex,
    },
    state::AppState,
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(catalog_listing))
        .routes(routes!(catalog_media))
        .routes(routes!(app_listing))
        .routes(routes!(app_media))
}

#[derive(Serialize, ToSchema)]
pub struct ListingShotOut {
    /// What the picture shows: a text, or texts by language.
    #[schema(value_type = Object)]
    pub alt: Value,
}

#[derive(Serialize, ToSchema)]
pub struct ListingReleaseOut {
    pub version: String,
    /// `stable` or `beta`
    pub channel: String,
    pub published: DateTime<Utc>,
    pub size: u64,
    pub changelog: Option<String>,
    /// It suits this version of work.
    pub compatible: bool,
}

#[derive(Serialize, ToSchema)]
pub struct ListingOut {
    pub id: String,
    pub name: String,
    /// The short description: a text, or texts by language.
    #[schema(value_type = Object)]
    pub summary: Value,
    /// The longer description, if there is one: a text, or texts by language.
    #[schema(value_type = Option<Object>)]
    pub details: Option<Value>,
    pub categories: Vec<String>,
    /// There is an icon: `media/icon`.
    pub has_icon: bool,
    /// The pictures, in order: `media/shot-0`, `media/shot-1` and so on.
    pub screenshots: Vec<ListingShotOut>,
    pub homepage: Option<String>,
    pub support: Option<String>,
    pub privacy: Option<String>,
    pub source: Option<String>,
    pub license: Option<String>,
    /// Who made the app (from the package), or who runs the repository (from the index).
    pub publisher: Option<String>,
    pub publisher_url: Option<String>,
    /// The version this is about: the one installed, or the one that would be installed.
    pub version: Option<String>,
    /// What the version asks for, by scope.
    pub scopes: Vec<String>,
    /// Releases on offer, newest first (empty for an installed app).
    pub releases: Vec<ListingReleaseOut>,
}

fn to_value(t: &Text) -> Value {
    serde_json::to_value(t).unwrap_or(Value::Null)
}

fn shots_of(alts: impl Iterator<Item = Value>) -> Vec<ListingShotOut> {
    alts.map(|alt| ListingShotOut { alt }).collect()
}

/// Which picture a name asks for.
enum Pic {
    Icon,
    Shot(usize),
}

fn pic(name: &str) -> Option<Pic> {
    if name == "icon" {
        return Some(Pic::Icon);
    }
    let n: usize = name.strip_prefix("shot-")?.parse().ok()?;
    (n < crate::services::extensions::manifest::MAX_SCREENSHOTS).then_some(Pic::Shot(n))
}

/// The picture as a response: its type is what its bytes are (never what a file or a server called it),
/// and it carries nothing that could run if it were opened on its own.
fn image(bytes: Bytes) -> ApiResult<Response<Body>> {
    let kind = media::sniff(&bytes).ok_or(ApiError::NotFound)?;
    Response::builder()
        .header(header::CONTENT_TYPE, kind)
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::CACHE_CONTROL, "private, max-age=3600")
        .header(
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; sandbox",
        )
        .body(Body::from(bytes))
        .map_err(|e| ApiError::Internal(Box::new(e)))
}

async fn available(s: &AppState, id: Uuid) -> ApiResult<RepoRow> {
    sqlx::query_as(
        "SELECT id, url, name, description, maintainer, keys, pending_keys, status, last_error, index, fetched_at, enabled
           FROM extension_repositories WHERE id = $1 AND enabled AND status = 'ok'",
    )
    .bind(id)
    .fetch_optional(&s.db)
    .await?
    .ok_or(ApiError::NotFound)
}

/// About an app a repository offers, from the index it was read from.
#[utoipa::path(get, operation_id = "catalogListing", path = "/admin/extensions/catalog/{repository_id}/{id}", tag = "extensions",
    params(("repository_id" = Uuid, Path), ("id" = String, Path)),
    responses((status = 200, body = ListingOut), (status = 404)), security(("bearer" = [])))]
async fn catalog_listing(
    State(s): State<AppState>,
    user: AuthUser,
    Path((repository, id)): Path<(Uuid, String)>,
) -> ApiResult<Json<ListingOut>> {
    require_admin(&s, &user).await?;
    let repo = available(&s, repository).await?;
    let e = repo.index.find(&id).ok_or(ApiError::NotFound)?;
    let running = &s.config.version;
    let fits = |r: &crate::services::extensions::index::Release| {
        r.compatibility
            .as_deref()
            .is_none_or(|c| compatible(c, running).unwrap_or(false))
    };
    let pick = e.pick(None, fits);
    let mut releases: Vec<_> = e
        .releases
        .iter()
        .filter(|r| !r.yanked.unwrap_or(false))
        .collect();
    releases.sort_by_key(|a| std::cmp::Reverse(a.published));
    let maintainer: crate::services::extensions::index::Maintainer = serde_json::from_value(
        repo.maintainer.clone(),
    )
    .unwrap_or(crate::services::extensions::index::Maintainer {
        name: repo.name.clone(),
        url: None,
        contact: None,
    });
    Ok(Json(ListingOut {
        id: e.id.clone(),
        name: e.name.clone(),
        summary: Value::String(e.summary.clone()),
        details: e.details.as_ref().map(to_value),
        categories: e.categories.clone().unwrap_or_default(),
        has_icon: e.icon.is_some(),
        screenshots: shots_of(e.screenshots.iter().flatten().map(|x| to_value(&x.alt))),
        homepage: e.homepage.clone(),
        support: e.support.clone(),
        privacy: e.privacy.clone(),
        source: None,
        license: None,
        publisher: Some(maintainer.name),
        publisher_url: maintainer.url,
        version: pick.map(|p| p.version.clone()),
        scopes: pick.and_then(|p| p.scopes.clone()).unwrap_or_default(),
        releases: releases
            .into_iter()
            .take(10)
            .map(|r| ListingReleaseOut {
                version: r.version.clone(),
                channel: r.channel.clone().unwrap_or_else(|| "stable".into()),
                published: r.published,
                size: r.size,
                changelog: r.changelog.clone(),
                compatible: fits(r),
            })
            .collect(),
    }))
}

/// A picture of an app a repository offers: fetched from the address the index names, held to the hash
/// the index states, small, and checked by its bytes.
#[utoipa::path(get, operation_id = "catalogMedia", path = "/admin/extensions/catalog/{repository_id}/{id}/media/{name}", tag = "extensions",
    params(("repository_id" = Uuid, Path), ("id" = String, Path), ("name" = String, Path)),
    responses((status = 200, content_type = "image/*"), (status = 404)), security(("bearer" = [])))]
async fn catalog_media(
    State(s): State<AppState>,
    user: AuthUser,
    Path((repository, id, name)): Path<(Uuid, String, String)>,
) -> ApiResult<Response<Body>> {
    require_admin(&s, &user).await?;
    let repo = available(&s, repository).await?;
    let e = repo.index.find(&id).ok_or(ApiError::NotFound)?;
    let (reference, pinned) = match pic(&name).ok_or(ApiError::NotFound)? {
        Pic::Icon => (e.icon.as_deref().ok_or(ApiError::NotFound)?, None),
        Pic::Shot(n) => {
            let shot = e
                .screenshots
                .as_deref()
                .and_then(|x| x.get(n))
                .ok_or(ApiError::NotFound)?;
            (shot.url.as_str(), Some(shot.sha256.as_str()))
        }
    };
    let base = Url::parse(&repo.url).map_err(|_| ApiError::NotFound)?;
    let url = Index::resolve(&base, reference).map_err(api_error)?;
    // A picture with a hash is cached by it; an icon, which has none, by the address.
    let key = pinned.map_or_else(|| format!("u:{url}"), str::to_owned);
    if let Some(hit) = media::cached(&key) {
        return image(hit);
    }
    let bytes = fetch::get(
        url.as_str(),
        MAX_IMAGE_BYTES as usize,
        Rules {
            allow_private: s.config.extensions_allow_private,
            allow_http: s.config.extensions_allow_http,
        },
    )
    .await
    .map_err(api_error)?;
    if pinned.is_some_and(|h| sha256_hex(&bytes) != h) {
        tracing::warn!("a repository picture does not match its hash: {id}");
        return Err(ApiError::NotFound);
    }
    let bytes = Bytes::from(bytes);
    // Only what is a picture is kept.
    if media::sniff(&bytes).is_some() {
        media::remember(&key, bytes.clone());
    }
    image(bytes)
}

struct Installed {
    manifest: Manifest,
    sha256: String,
    storage_key: String,
}

async fn installed(s: &AppState, id: Uuid) -> ApiResult<Installed> {
    let (manifest, sha256, storage_key): (Value, String, String) = sqlx::query_as(
        "SELECT p.manifest, p.sha256, p.storage_key
           FROM extension_installations i JOIN extension_packages p ON p.id = i.package_id WHERE i.id = $1",
    )
    .bind(id)
    .fetch_optional(&s.db)
    .await?
    .ok_or(ApiError::NotFound)?;
    Ok(Installed {
        manifest: serde_json::from_value(manifest).map_err(|e| ApiError::Internal(Box::new(e)))?,
        sha256,
        storage_key,
    })
}

/// About an installed app, from the package that is installed (so from what its maker signed).
#[utoipa::path(get, operation_id = "appListing", path = "/admin/extensions/apps/{id}/listing", tag = "extensions",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = ListingOut), (status = 404)), security(("bearer" = [])))]
async fn app_listing(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ListingOut>> {
    require_admin(&s, &user).await?;
    let m = installed(&s, id).await?.manifest;
    let l = m.listing.as_ref();
    Ok(Json(ListingOut {
        id: m.id.clone(),
        name: m.name.clone(),
        summary: to_value(&m.description),
        details: l.and_then(|l| l.details.as_ref()).map(to_value),
        categories: m.categories.clone().unwrap_or_default(),
        has_icon: m.icon.is_some(),
        screenshots: shots_of(
            m.listing
                .iter()
                .flat_map(|l| l.screenshots.iter().flatten())
                .map(|x| to_value(&x.alt)),
        ),
        homepage: m.homepage.clone(),
        support: l.and_then(|l| l.support.clone()),
        privacy: l.and_then(|l| l.privacy.clone()),
        source: m.source.clone(),
        license: Some(m.license.clone()),
        publisher: Some(m.author.name.clone()),
        publisher_url: m.author.url.clone(),
        version: Some(m.version.clone()),
        scopes: m
            .scopes
            .iter()
            .flatten()
            .map(|g| g.scope.as_str())
            .collect(),
        releases: vec![],
    }))
}

/// A picture of an installed app, read from its package.
#[utoipa::path(get, operation_id = "appMedia", path = "/admin/extensions/apps/{id}/media/{name}", tag = "extensions",
    params(("id" = Uuid, Path), ("name" = String, Path)),
    responses((status = 200, content_type = "image/*"), (status = 404)), security(("bearer" = [])))]
async fn app_media(
    State(s): State<AppState>,
    user: AuthUser,
    Path((id, name)): Path<(Uuid, String)>,
) -> ApiResult<Response<Body>> {
    require_admin(&s, &user).await?;
    let app = installed(&s, id).await?;
    let path = match pic(&name).ok_or(ApiError::NotFound)? {
        Pic::Icon => app.manifest.icon.clone(),
        Pic::Shot(n) => app.manifest.screenshot_paths().nth(n).map(str::to_owned),
    }
    .ok_or(ApiError::NotFound)?;
    if let Some(hit) = media::cached(&format!("p:{}:{path}", app.sha256)) {
        return image(hit);
    }
    let key = app
        .storage_key
        .parse::<Uuid>()
        .map_err(|e| ApiError::Internal(Box::new(e)))?;
    let package_bytes = s.storage.get(key).await?;
    // The bytes come from file storage, which is not trusted blindly: they must be the package signed.
    if sha256_hex(&package_bytes) != app.sha256 {
        return Err(ApiError::Internal(Box::new(std::io::Error::other(
            "a stored package does not match its hash",
        ))));
    }
    let wanted = path.clone();
    let file = tokio::task::spawn_blocking(move || {
        package::read_file(&package_bytes, &wanted, MAX_IMAGE_BYTES)
    })
    .await
    .map_err(|e| ApiError::Internal(Box::new(e)))?
    .map_err(api_error)?
    .ok_or(ApiError::NotFound)?;
    let bytes = Bytes::from(file);
    if media::sniff(&bytes).is_some() {
        media::remember(&format!("p:{}:{path}", app.sha256), bytes.clone());
    }
    image(bytes)
}
