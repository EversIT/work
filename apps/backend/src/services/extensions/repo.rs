//! Repositories and installations in the database: adding a repository (and pinning its keys),
//! refreshing its index, preparing and confirming an install, uninstalling.
//!
//! The order of checks when a package is prepared is fixed on purpose: size, then the hash from the
//! index, then the signature against a key an administrator pinned, then the revoked list, and only
//! then is the archive opened. Nothing in a package is looked at before it has proved where it came from.

use std::collections::BTreeSet;

use bytes::Bytes;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::types::Json;
use url::Url;
use uuid::Uuid;

use super::{
    fetch::{self, Rules},
    index::{Index, Release},
    manifest::{compatible, Manifest, RuntimeType, Scope},
    package, runtime,
    sign::{self, normalize_fingerprint, PublicKey},
    ExtError, MAX_INDEX_BYTES, MAX_PACKAGE_BYTES,
};
use crate::{error::ApiError, state::AppState};

/// A key an administrator confirmed.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PinnedKey {
    pub id: String,
    pub public_key: String,
    pub fingerprint: String,
}

impl PinnedKey {
    fn key(&self) -> PublicKey {
        PublicKey {
            id: self.id.clone(),
            public_key: self.public_key.clone(),
        }
    }
}

#[derive(sqlx::FromRow)]
pub struct RepoRow {
    pub id: Uuid,
    pub url: String,
    pub name: String,
    pub description: String,
    pub maintainer: Value,
    pub keys: Json<Vec<PinnedKey>>,
    pub pending_keys: Option<Json<Vec<PinnedKey>>>,
    pub status: String,
    pub last_error: Option<String>,
    pub index: Json<Index>,
    pub fetched_at: chrono::DateTime<chrono::Utc>,
    pub enabled: bool,
}

const REPO_BY_ID: &str = "SELECT id, url, name, description, maintainer, keys, pending_keys, status, last_error, index, fetched_at, enabled FROM extension_repositories WHERE id = $1";

fn rules(s: &AppState) -> Rules {
    Rules {
        allow_private: s.config.extensions_allow_private,
        allow_http: s.config.extensions_allow_http,
    }
}

/// What a failed check shows an administrator. Fetch trouble is a bad gateway, a broken format or an
/// untrusted package a bad request.
pub fn api_error(e: ExtError) -> ApiError {
    match e {
        ExtError::Invalid(m) | ExtError::Untrusted(m) => ApiError::BadRequest(m),
        ExtError::Fetch(m) => {
            tracing::warn!("extension repository: {m}");
            ApiError::BadGateway("the repository could not be read")
        }
    }
}

fn pin(keys: &[PublicKey]) -> Result<Vec<PinnedKey>, ExtError> {
    keys.iter()
        .map(|k| {
            Ok(PinnedKey {
                id: k.id.clone(),
                public_key: k.public_key.clone(),
                fingerprint: k.fingerprint()?,
            })
        })
        .collect()
}

pub async fn fetch_index(s: &AppState, url: &Url) -> Result<Index, ExtError> {
    let bytes = fetch::get(url.as_str(), MAX_INDEX_BYTES, rules(s)).await?;
    Index::parse(&bytes)
}

/// What an administrator sees before trusting a repository.
pub struct Preview {
    pub url: Url,
    pub index: Index,
    pub keys: Vec<PinnedKey>,
}

pub async fn preview(s: &AppState, input: &str) -> Result<Preview, ExtError> {
    let url = fetch::index_url(input)?;
    let index = fetch_index(s, &url).await?;
    let keys = pin(&index.keys())?;
    Ok(Preview { url, index, keys })
}

fn same_fingerprints(a: &[PinnedKey], confirmed: &[String]) -> bool {
    let want: BTreeSet<String> = a
        .iter()
        .map(|k| normalize_fingerprint(&k.fingerprint))
        .collect();
    let got: BTreeSet<String> = confirmed.iter().map(|f| normalize_fingerprint(f)).collect();
    want == got
}

/// Adds the repository. The administrator must have confirmed **exactly** the fingerprints the index
/// shows now; if the index changed since the preview, nothing is pinned.
pub async fn add(
    s: &AppState,
    by: Uuid,
    input: &str,
    confirmed: &[String],
) -> Result<RepoRow, ApiError> {
    let p = preview(s, input).await.map_err(api_error)?;
    if !same_fingerprints(&p.keys, confirmed) {
        return Err(ApiError::BadRequest(
            "the keys of the repository are not the ones you confirmed".into(),
        ));
    }
    let id = Uuid::new_v4();
    let maintainer =
        serde_json::to_value(&p.index.maintainer).map_err(|e| ApiError::Internal(Box::new(e)))?;
    sqlx::query(
        "INSERT INTO extension_repositories (id, url, slug, name, description, maintainer, keys, index, added_by)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    )
    .bind(id)
    .bind(p.url.as_str())
    .bind(&p.index.id)
    .bind(&p.index.name)
    .bind(p.index.description.clone().unwrap_or_default())
    .bind(maintainer)
    .bind(Json(&p.keys))
    .bind(Json(&p.index))
    .bind(by)
    .execute(&s.db)
    .await?;
    store_revoked(s, id, &p.index).await?;
    postpone(s, id).await?;
    load(s, id).await
}

pub async fn load(s: &AppState, id: Uuid) -> Result<RepoRow, ApiError> {
    sqlx::query_as(REPO_BY_ID)
        .bind(id)
        .fetch_optional(&s.db)
        .await?
        .ok_or(ApiError::NotFound)
}

/// Stores the repository's revoked list and switches off what was installed from it and is on it.
/// Returns the ids of the apps that were switched off now.
async fn store_revoked(s: &AppState, repo: Uuid, index: &Index) -> Result<Vec<String>, ApiError> {
    let mut tx = s.db.begin().await?;
    sqlx::query("DELETE FROM extension_revoked WHERE repository_id = $1")
        .bind(repo)
        .execute(&mut *tx)
        .await?;
    for r in index.revoked.iter().flatten() {
        sqlx::query(
            "INSERT INTO extension_revoked (repository_id, sha256, ext_id, version, reason, since)
             VALUES ($1,$2,$3,$4,$5,$6) ON CONFLICT DO NOTHING",
        )
        .bind(repo)
        .bind(&r.sha256)
        .bind(&r.id)
        .bind(&r.version)
        .bind(&r.reason)
        .bind(r.since)
        .execute(&mut *tx)
        .await?;
    }
    // What was installed from this repository and is now revoked stops running.
    let switched_off: Vec<(String,)> = sqlx::query_as(
        "UPDATE extension_installations i SET status = 'revoked', updated_at = now()
           FROM extension_packages p
          WHERE p.id = i.package_id AND i.repository_id = $1 AND i.status <> 'revoked'
            AND EXISTS (SELECT 1 FROM extension_revoked r WHERE r.repository_id = $1 AND r.sha256 = p.sha256)
        RETURNING i.ext_id",
    )
    .bind(repo)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(switched_off.into_iter().map(|(id,)| id).collect())
}

/// Reads the index again. An index whose keys are not all pinned is **not** adopted: its keys wait for
/// an administrator, and the last index that was trusted stays in use.
pub async fn refresh(s: &AppState, id: Uuid) -> Result<RepoRow, ApiError> {
    Ok(refresh_reporting(s, id).await?.0)
}

/// Like `refresh`, and also says which installed apps this read switched off.
pub async fn refresh_reporting(s: &AppState, id: Uuid) -> Result<(RepoRow, Vec<String>), ApiError> {
    let row = load(s, id).await?;
    let url = Url::parse(&row.url).map_err(|e| ApiError::Internal(Box::new(e)))?;
    let index = match fetch_index(s, &url).await {
        Ok(i) => i,
        Err(e) => {
            let msg = match &e {
                ExtError::Invalid(m) | ExtError::Untrusted(m) | ExtError::Fetch(m) => m.clone(),
            };
            sqlx::query(
                "UPDATE extension_repositories SET status = 'error', last_error = $2 WHERE id = $1",
            )
            .bind(id)
            .bind(msg)
            .execute(&s.db)
            .await?;
            postpone(s, id).await?;
            return Ok((load(s, id).await?, Vec::new()));
        }
    };
    let offered = pin(&index.keys()).map_err(api_error)?;
    let new: Vec<&PinnedKey> = offered
        .iter()
        .filter(|k| !row.keys.iter().any(|p| p.public_key == k.public_key))
        .collect();
    if !new.is_empty() {
        sqlx::query(
            "UPDATE extension_repositories SET status = 'key_changed', pending_keys = $2, last_error = NULL WHERE id = $1",
        )
        .bind(id)
        .bind(Json(&offered))
        .execute(&s.db)
        .await?;
        postpone(s, id).await?;
        return Ok((load(s, id).await?, Vec::new()));
    }
    let maintainer =
        serde_json::to_value(&index.maintainer).map_err(|e| ApiError::Internal(Box::new(e)))?;
    sqlx::query(
        "UPDATE extension_repositories SET status = 'ok', last_error = NULL, pending_keys = NULL, slug = $2,
                name = $3, description = $4, maintainer = $5, index = $6, fetched_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(&index.id)
    .bind(&index.name)
    .bind(index.description.clone().unwrap_or_default())
    .bind(maintainer)
    .bind(Json(&index))
    .execute(&s.db)
    .await?;
    let switched_off = store_revoked(s, id, &index).await?;
    postpone(s, id).await?;
    Ok((load(s, id).await?, switched_off))
}

/// The next scheduled read is one interval from now; a read by an administrator counts too.
async fn postpone(s: &AppState, id: Uuid) -> Result<(), ApiError> {
    sqlx::query(
        "UPDATE extension_repositories SET next_check_at = now() + make_interval(mins => $2) WHERE id = $1",
    )
    .bind(id)
    .bind(s.config.extensions_refresh_minutes.max(5) as i32)
    .execute(&s.db)
    .await?;
    Ok(())
}

/// Pins the keys the repository offers now, after an administrator compared the fingerprints.
pub async fn confirm_keys(
    s: &AppState,
    id: Uuid,
    confirmed: &[String],
) -> Result<RepoRow, ApiError> {
    let row = load(s, id).await?;
    let pending = row
        .pending_keys
        .as_ref()
        .ok_or_else(|| ApiError::BadRequest("no new keys are waiting".into()))?;
    if !same_fingerprints(&pending.0, confirmed) {
        return Err(ApiError::BadRequest(
            "the keys of the repository are not the ones you confirmed".into(),
        ));
    }
    sqlx::query("UPDATE extension_repositories SET keys = $2, pending_keys = NULL WHERE id = $1")
        .bind(id)
        .bind(Json(&pending.0))
        .execute(&s.db)
        .await?;
    refresh(s, id).await
}

// ---- installing --------------------------------------------------------------------------------

#[derive(sqlx::FromRow)]
pub struct PackageRow {
    pub id: Uuid,
    pub sha256: String,
    pub ext_id: String,
    pub version: String,
    pub size_bytes: i64,
    pub manifest: Value,
    pub repository_id: Option<Uuid>,
    pub source_label: String,
}

const PACKAGE_BY_SHA: &str = "SELECT id, sha256, ext_id, version, size_bytes, storage_key, manifest, repository_id, source_label FROM extension_packages WHERE sha256 = $1";

#[derive(sqlx::FromRow)]
pub struct InstalledRow {
    pub id: Uuid,
    pub package_id: Uuid,
    pub repository_id: Option<Uuid>,
    pub granted_scopes: Value,
}

async fn installed(s: &AppState, ext_id: &str) -> Result<Option<(InstalledRow, String)>, ApiError> {
    let row: Option<InstalledRow> = sqlx::query_as(
        "SELECT id, package_id, repository_id, granted_scopes FROM extension_installations WHERE ext_id = $1",
    )
    .bind(ext_id)
    .fetch_optional(&s.db)
    .await?;
    let Some(row) = row else { return Ok(None) };
    let (version,): (String,) =
        sqlx::query_as("SELECT version FROM extension_packages WHERE id = $1")
            .bind(row.package_id)
            .fetch_one(&s.db)
            .await?;
    Ok(Some((row, version)))
}

/// What an administrator is shown before agreeing.
pub struct Prepared {
    pub package: PackageRow,
    pub manifest: Manifest,
    pub repository: RepoRow,
    pub installed_version: Option<String>,
    /// Scopes the installed version did not have (all of them on a first install).
    pub new_scopes: Vec<Scope>,
}

/// Downloads a release, checks it and keeps it. Installs nothing.
pub async fn prepare(
    s: &AppState,
    repo_id: Uuid,
    ext_id: &str,
    version: Option<&str>,
) -> Result<Prepared, ApiError> {
    // Read the index again first, so a revocation made a minute ago counts.
    let repo = refresh(s, repo_id).await?;
    if !repo.enabled {
        return Err(ApiError::BadRequest(
            "this repository is switched off".into(),
        ));
    }
    match repo.status.as_str() {
        "ok" => {}
        "key_changed" => {
            return Err(ApiError::BadRequest(
                "the repository has new keys that wait for your confirmation".into(),
            ))
        }
        _ => {
            return Err(ApiError::BadRequest(
                "the repository could not be read".into(),
            ))
        }
    }
    let ext = repo.index.find(ext_id).ok_or(ApiError::NotFound)?;
    let running = &s.config.version;
    let fits = |r: &Release| {
        r.compatibility
            .as_deref()
            .is_none_or(|c| compatible(c, running).unwrap_or(false))
    };
    let release = ext
        .pick(version, fits)
        .ok_or_else(|| ApiError::BadRequest("no release fits this version of work".into()))?
        .clone();

    // A repository only updates what it installed itself.
    let current = installed(s, ext_id).await?;
    if let Some((row, have)) = &current {
        if row.repository_id != Some(repo.id) {
            return Err(ApiError::BadRequest(
                "this app is installed from another source; remove it first or update it from there".into(),
            ));
        }
        let (a, b) = (
            semver::Version::parse(&release.version),
            semver::Version::parse(have),
        );
        if matches!((a, b), (Ok(a), Ok(b)) if a <= b) {
            return Err(ApiError::BadRequest(
                "the installed version is the same or newer".into(),
            ));
        }
    }

    let package_url = Index::resolve(
        &Url::parse(&repo.url).map_err(|e| ApiError::Internal(Box::new(e)))?,
        &release.url,
    )
    .map_err(api_error)?;
    let bytes = fetch::get(
        package_url.as_str(),
        (release.size as usize).min(MAX_PACKAGE_BYTES),
        rules(s),
    )
    .await
    .map_err(api_error)?;

    // 1. size, 2. hash, 3. signature, 4. revoked, and only then the archive.
    if bytes.len() as u64 != release.size {
        return Err(ApiError::BadRequest(
            "the package does not have the size the index promises".into(),
        ));
    }
    let hash = sign::sha256_hex(&bytes);
    if hash != release.sha256 {
        return Err(ApiError::BadRequest(
            "the package does not match the hash in the index".into(),
        ));
    }
    let key = repo
        .keys
        .iter()
        .find(|k| k.id == release.signature.key_id)
        .ok_or_else(|| {
            ApiError::BadRequest("the package is signed with a key you have not confirmed".into())
        })?
        .key();
    sign::verify(
        &key,
        ext_id,
        &release.version,
        &hash,
        &release.signature.value,
    )
    .map_err(api_error)?;
    let revoked: Option<(i32,)> =
        sqlx::query_as("SELECT 1 FROM extension_revoked WHERE repository_id = $1 AND sha256 = $2")
            .bind(repo.id)
            .bind(&hash)
            .fetch_optional(&s.db)
            .await?;
    if revoked.is_some() {
        return Err(ApiError::BadRequest(
            "this package was revoked by its repository".into(),
        ));
    }

    let inspected = package::inspect(&bytes).map_err(api_error)?;
    let m = &inspected.manifest;
    if m.id != ext_id || m.version != release.version {
        return Err(ApiError::BadRequest(
            "the manifest does not match what the index says the package is".into(),
        ));
    }
    if let Some(w) = &m.runtime.wasm {
        // A broken module is refused here, not on its first call.
        s.wasm
            .component(&hash, Bytes::from(bytes.clone()), &w.module)
            .await
            .map_err(|e| ApiError::BadRequest(e.to_string()))?;
    }
    if !compatible(&m.compatibility.work, running).map_err(api_error)? {
        return Err(ApiError::BadRequest(format!(
            "this app needs work {}",
            m.compatibility.work
        )));
    }

    // Keep the package once; a second prepare of the same bytes reuses it.
    let existing: Option<PackageRow> = sqlx::query_as(PACKAGE_BY_SHA)
        .bind(&hash)
        .fetch_optional(&s.db)
        .await?;
    let package = match existing {
        Some(p) => {
            // Used again now, so it is not one of the forgotten ones `discard_unused` drops below.
            sqlx::query("UPDATE extension_packages SET created_at = now() WHERE id = $1")
                .bind(p.id)
                .execute(&s.db)
                .await?;
            p
        }
        None => {
            let key = Uuid::new_v4();
            s.storage.put(key, Bytes::from(bytes.clone())).await?;
            let id = Uuid::new_v4();
            let inserted = sqlx::query(
                "INSERT INTO extension_packages (id, sha256, ext_id, version, size_bytes, storage_key, manifest, repository_id, source_label)
                 VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
            )
            .bind(id)
            .bind(&hash)
            .bind(&m.id)
            .bind(&m.version)
            .bind(bytes.len() as i64)
            .bind(key.to_string())
            .bind(&inspected.manifest_json)
            .bind(repo.id)
            .bind(&repo.name)
            .execute(&s.db)
            .await;
            if let Err(e) = inserted {
                s.storage.delete(key).await; // nothing refers to the file
                                             // A concurrent prepare stored the same package first: use that one.
                if !matches!(&e, sqlx::Error::Database(d) if d.is_unique_violation()) {
                    return Err(e.into());
                }
            }
            sqlx::query_as(PACKAGE_BY_SHA)
                .bind(&hash)
                .fetch_one(&s.db)
                .await?
        }
    };
    discard_unused(s).await;

    let had: BTreeSet<String> = match &current {
        Some((row, _)) => serde_json::from_value(row.granted_scopes.clone()).unwrap_or_default(),
        None => BTreeSet::new(),
    };
    let new_scopes = m
        .scope_set()
        .into_iter()
        .filter(|sc| !had.contains(&sc.as_str()))
        .collect();
    let installed_version = current.map(|(_, v)| v);
    Ok(Prepared {
        package,
        manifest: inspected.manifest,
        repository: repo,
        installed_version,
        new_scopes,
    })
}

/// Packages that were downloaded for a consent dialog and never installed are dropped after a day.
async fn discard_unused(s: &AppState) {
    let old: Result<Vec<(Uuid, String)>, _> = sqlx::query_as(
        "DELETE FROM extension_packages p
          WHERE p.created_at < now() - interval '1 day'
            AND NOT EXISTS (SELECT 1 FROM extension_installations i WHERE i.package_id = p.id)
        RETURNING p.id, p.storage_key",
    )
    .fetch_all(&s.db)
    .await;
    for (_, key) in old.unwrap_or_default() {
        if let Ok(k) = Uuid::parse_str(&key) {
            s.storage.delete(k).await;
        }
    }
}

/// The administrator's agreement, checked against the package that was shown. It must name exactly the
/// scopes and hosts the manifest asks for, so a package that changed after the dialog cannot slip more in.
pub async fn install(
    s: &AppState,
    by: Uuid,
    sha256: &str,
    approved_scopes: &[String],
    approved_egress: &[String],
) -> Result<(InstalledRow, PackageRow, Option<String>), ApiError> {
    let package: PackageRow = sqlx::query_as(PACKAGE_BY_SHA)
        .bind(sha256)
        .fetch_optional(&s.db)
        .await?
        .ok_or(ApiError::NotFound)?;
    let manifest = Manifest::parse(
        &serde_json::to_vec(&package.manifest).map_err(|e| ApiError::Internal(Box::new(e)))?,
    )
    .map_err(api_error)?;

    let want: BTreeSet<String> = manifest
        .scope_set()
        .into_iter()
        .map(Scope::as_str)
        .collect();
    let got: BTreeSet<String> = approved_scopes.iter().cloned().collect();
    if want != got
        || manifest.egress_set() != approved_egress.iter().cloned().collect::<BTreeSet<_>>()
    {
        return Err(ApiError::BadRequest(
            "what you approved is not what this package asks for".into(),
        ));
    }

    let repo_id = package
        .repository_id
        .ok_or_else(|| ApiError::BadRequest("the repository of this package was removed".into()))?;
    let repo = load(s, repo_id).await?;
    if !repo.enabled || repo.status != "ok" {
        return Err(ApiError::BadRequest(
            "the repository is not available".into(),
        ));
    }
    let revoked: Option<(i32,)> =
        sqlx::query_as("SELECT 1 FROM extension_revoked WHERE repository_id = $1 AND sha256 = $2")
            .bind(repo_id)
            .bind(sha256)
            .fetch_optional(&s.db)
            .await?;
    if revoked.is_some() {
        return Err(ApiError::BadRequest(
            "this package was revoked by its repository".into(),
        ));
    }
    if !compatible(&manifest.compatibility.work, &s.config.version).map_err(api_error)? {
        return Err(ApiError::BadRequest(format!(
            "this app needs work {}",
            manifest.compatibility.work
        )));
    }

    // Secrets are kept sealed with the instance's key, and so is the secret that signs calls to a server.
    let has_secret = manifest
        .settings
        .iter()
        .flatten()
        .any(|f| f.secret.unwrap_or(false));
    if (manifest.runtime.kind == RuntimeType::Http || has_secret)
        && s.config.encryption_key.is_none()
    {
        return Err(ApiError::BadRequest(
            "apps with their own server or with secret settings need WORK_ENCRYPTION_KEY to be set"
                .into(),
        ));
    }

    let previous = installed(s, &package.ext_id).await?;
    let previous_version = previous.as_ref().map(|(_, v)| v.clone());
    if let Some((row, have)) = &previous {
        if row.repository_id != Some(repo_id) {
            return Err(ApiError::BadRequest(
                "this app is installed from another source".into(),
            ));
        }
        let (a, b) = (
            semver::Version::parse(&package.version),
            semver::Version::parse(have),
        );
        if matches!((a, b), (Ok(a), Ok(b)) if a <= b) {
            return Err(ApiError::BadRequest(
                "the installed version is the same or newer".into(),
            ));
        }
    }

    let id = Uuid::new_v4();
    let scopes = serde_json::to_value(&want).map_err(|e| ApiError::Internal(Box::new(e)))?;
    let egress =
        serde_json::to_value(manifest.egress_set()).map_err(|e| ApiError::Internal(Box::new(e)))?;
    // A disabled app stays disabled across an update; a revoked one is replaced by a package that is not.
    sqlx::query(
        "INSERT INTO extension_installations (id, ext_id, package_id, repository_id, granted_scopes, granted_egress, installed_by)
         VALUES ($1,$2,$3,$4,$5,$6,$7)
         ON CONFLICT (ext_id) DO UPDATE SET package_id = EXCLUDED.package_id, repository_id = EXCLUDED.repository_id,
             granted_scopes = EXCLUDED.granted_scopes, granted_egress = EXCLUDED.granted_egress, updated_at = now(),
             status = CASE WHEN extension_installations.status = 'disabled' THEN 'disabled' ELSE 'enabled' END",
    )
    .bind(id)
    .bind(&package.ext_id)
    .bind(package.id)
    .bind(repo_id)
    .bind(scopes)
    .bind(egress)
    .bind(by)
    .execute(&s.db)
    .await?;
    let (row, _) = installed(s, &package.ext_id)
        .await?
        .ok_or(ApiError::NotFound)?;
    // An app with its own server gets the secret that signs calls to it, sealed with the instance's
    // key and bound to this installation. An update keeps the secret it has.
    if manifest.runtime.kind == RuntimeType::Http {
        let key = s.config.encryption_key.as_ref().ok_or_else(|| {
            ApiError::BadRequest(
                "apps with their own server need WORK_ENCRYPTION_KEY to be set".into(),
            )
        })?;
        sqlx::query(
            "UPDATE extension_installations SET secret_enc = $2 WHERE id = $1 AND secret_enc IS NULL",
        )
        .bind(row.id)
        .bind(runtime::seal_secret(key, row.id, &runtime::new_secret()))
        .execute(&s.db)
        .await?;
    }
    Ok((row, package, previous_version))
}

/// Removes an installation. What the app kept in work's storage (`storage.*`) belongs to the app, not to
/// the installation, so a new version or a reinstall finds it again; it goes only if `delete_data` says
/// so, in the same transaction, and the number of entries that went is returned.
pub async fn uninstall(
    s: &AppState,
    installation: Uuid,
    delete_data: bool,
) -> Result<(String, u64), ApiError> {
    let mut tx = s.db.begin().await?;
    let (ext_id,): (String,) =
        sqlx::query_as("DELETE FROM extension_installations WHERE id = $1 RETURNING ext_id")
            .bind(installation)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(ApiError::NotFound)?;
    super::service_account::retire(&mut tx, installation).await?;
    let deleted = if delete_data {
        sqlx::query("DELETE FROM extension_storage WHERE ext_id = $1")
            .bind(&ext_id)
            .execute(&mut *tx)
            .await?
            .rows_affected()
    } else {
        0
    };
    tx.commit().await?;
    discard_unused(s).await;
    Ok((ext_id, deleted))
}

/// What apps that are no longer installed left behind: the ext_id, entries and bytes.
pub async fn leftovers(
    s: &AppState,
) -> Result<Vec<(String, i64, i64, chrono::DateTime<chrono::Utc>)>, ApiError> {
    Ok(sqlx::query_as(
        "SELECT ext_id, count(*), coalesce(sum(size), 0)::bigint, max(updated_at)
           FROM extension_storage st
          WHERE NOT EXISTS (SELECT 1 FROM extension_installations i WHERE i.ext_id = st.ext_id)
          GROUP BY ext_id ORDER BY ext_id",
    )
    .fetch_all(&s.db)
    .await?)
}

/// Deletes what a removed app left behind. An app that is installed keeps its data: `None`.
pub async fn delete_leftovers(s: &AppState, ext_id: &str) -> Result<Option<u64>, ApiError> {
    let n = sqlx::query(
        "DELETE FROM extension_storage st WHERE st.ext_id = $1
            AND NOT EXISTS (SELECT 1 FROM extension_installations i WHERE i.ext_id = st.ext_id)",
    )
    .bind(ext_id)
    .execute(&s.db)
    .await?
    .rows_affected();
    Ok((n > 0).then_some(n))
}
