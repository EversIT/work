//! Where backups are kept: a folder in the server's backup directory, an S3-compatible bucket
//! (AWS, MinIO, Wasabi, Hetzner, Cloudflare R2, …) or an Azure Blob container. Access keys are
//! stored encrypted with `WORK_ENCRYPTION_KEY`, bound to the target's id, and never sent back.

use std::{path::Path as FsPath, sync::Arc};

use futures_util::StreamExt;
use object_store::{
    aws::AmazonS3Builder, azure::MicrosoftAzureBuilder, buffered::BufWriter,
    local::LocalFileSystem, path::Path, prefix::PrefixStore, ObjectStore, ObjectStoreExt,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::types::Json as SqlJson;
use tokio::io::AsyncWriteExt;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{services::integrations, state::AppState};

#[derive(Clone, sqlx::FromRow)]
pub struct Target {
    pub id: Uuid,
    pub name: String,
    pub kind: String,
    pub config: SqlJson<Value>,
    pub secret: Option<Vec<u8>>,
    pub keep: i32,
}

/// Access keys of a target; stored encrypted.
#[derive(Serialize, Deserialize, ToSchema, Default, Clone)]
pub struct BackupSecret {
    pub access_key_id: Option<String>,
    pub secret_access_key: Option<String>,
    /// Azure storage account key.
    pub access_key: Option<String>,
}

pub fn seal(s: &AppState, id: Uuid, secret: &BackupSecret) -> Result<Vec<u8>, String> {
    let key = s
        .config
        .encryption_key
        .ok_or("storing access keys needs WORK_ENCRYPTION_KEY")?;
    let json = serde_json::to_vec(secret).map_err(|e| e.to_string())?;
    Ok(integrations::encrypt(&key, id.as_bytes(), &json))
}

fn open(s: &AppState, t: &Target) -> Result<BackupSecret, String> {
    match (&t.secret, s.config.encryption_key) {
        (None, _) => Ok(BackupSecret::default()),
        (Some(_), None) => Err("the target's keys need WORK_ENCRYPTION_KEY".into()),
        (Some(data), Some(key)) => integrations::decrypt(&key, t.id.as_bytes(), data)
            .and_then(|p| serde_json::from_slice(&p).ok())
            .ok_or_else(|| "the stored keys cannot be read; enter them again".into()),
    }
}

/// A folder name below the backup directory: plain segments only, so it can never leave it.
pub fn valid_folder(f: &str) -> bool {
    f.len() <= 200
        && f.split('/').all(|seg| {
            !seg.is_empty()
                && seg != "."
                && seg != ".."
                && seg
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        })
}

fn text(cfg: &Value, key: &str) -> Option<String> {
    cfg.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}

pub fn store(s: &AppState, t: &Target) -> Result<Arc<dyn ObjectStore>, String> {
    let cfg = &t.config.0;
    let secret = open(s, t)?;
    let base: Arc<dyn ObjectStore> = match t.kind.as_str() {
        "local" => {
            let folder = text(cfg, "folder").unwrap_or_else(|| "default".into());
            if !valid_folder(&folder) {
                return Err("invalid folder".into());
            }
            let dir = FsPath::new(&s.config.backup_dir).join(&folder);
            std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            return Ok(Arc::new(
                LocalFileSystem::new_with_prefix(&dir).map_err(|e| e.to_string())?,
            ));
        }
        "s3" => {
            let mut b = AmazonS3Builder::new()
                .with_bucket_name(text(cfg, "bucket").ok_or("bucket is missing")?)
                .with_region(text(cfg, "region").unwrap_or_else(|| "us-east-1".into()));
            if let Some(endpoint) = text(cfg, "endpoint") {
                b = b
                    .with_allow_http(endpoint.starts_with("http://"))
                    .with_endpoint(endpoint)
                    .with_virtual_hosted_style_request(false);
            }
            if let (Some(id), Some(key)) = (&secret.access_key_id, &secret.secret_access_key) {
                b = b.with_access_key_id(id).with_secret_access_key(key);
            }
            Arc::new(b.build().map_err(|e| e.to_string())?)
        }
        "azure" => {
            let mut b = MicrosoftAzureBuilder::new()
                .with_account(text(cfg, "account").ok_or("account is missing")?)
                .with_container_name(text(cfg, "container").ok_or("container is missing")?);
            if let Some(endpoint) = text(cfg, "endpoint") {
                b = b
                    .with_allow_http(endpoint.starts_with("http://"))
                    .with_endpoint(endpoint);
            }
            if let Some(key) = &secret.access_key {
                b = b.with_access_key(key);
            }
            Arc::new(b.build().map_err(|e| e.to_string())?)
        }
        other => return Err(format!("unknown target kind {other}")),
    };
    Ok(match text(cfg, "prefix") {
        Some(p) => Arc::new(PrefixStore::new(base, p.trim_matches('/').to_owned())),
        None => base,
    })
}

pub async fn load(s: &AppState, ids: &[Uuid]) -> Result<Vec<Target>, String> {
    sqlx::query_as(
        "SELECT id, name, kind, config, secret, keep FROM backup_targets WHERE id = ANY($1) ORDER BY name",
    )
    .bind(ids)
    .fetch_all(&s.db)
    .await
    .map_err(|e| e.to_string())
}

pub async fn load_one(s: &AppState, id: Uuid) -> Result<Option<Target>, String> {
    Ok(load(s, &[id]).await?.into_iter().next())
}

/// Copies a finished archive to the target, in parts (no size limit, little memory).
pub async fn upload(s: &AppState, t: &Target, file: &FsPath, name: &str) -> Result<(), String> {
    let store = store(s, t)?;
    let mut src = tokio::fs::File::open(file)
        .await
        .map_err(|e| e.to_string())?;
    let mut dst = BufWriter::new(store, Path::from(name));
    tokio::io::copy(&mut src, &mut dst)
        .await
        .map_err(|e| format!("upload to {}: {e}", t.name))?;
    dst.shutdown()
        .await
        .map_err(|e| format!("upload to {}: {e}", t.name))
}

/// Fetches a backup from the target into a local file.
pub async fn download(s: &AppState, t: &Target, name: &str, to: &FsPath) -> Result<(), String> {
    if !valid_object(name) {
        return Err("invalid backup name".into());
    }
    let store = store(s, t)?;
    let got = store
        .get(&Path::from(name))
        .await
        .map_err(|e| format!("{name}: {e}"))?;
    let mut stream = got.into_stream();
    let mut out = tokio::fs::File::create(to)
        .await
        .map_err(|e| e.to_string())?;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| e.to_string())?;
        out.write_all(&chunk).await.map_err(|e| e.to_string())?;
    }
    out.flush().await.map_err(|e| e.to_string())
}

/// Only names this instance writes can be read or deleted through the API.
pub fn valid_object(name: &str) -> bool {
    name.starts_with("work-backup-")
        && name.ends_with(".workbackup")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.'))
}

#[derive(Serialize, ToSchema, Clone)]
pub struct StoredBackup {
    pub name: String,
    pub size: u64,
    pub modified: chrono::DateTime<chrono::Utc>,
}

/// The backups kept at the target, newest first.
pub async fn list(s: &AppState, t: &Target) -> Result<Vec<StoredBackup>, String> {
    let store = store(s, t)?;
    let mut out = vec![];
    let mut items = store.list(None);
    while let Some(m) = items.next().await {
        let m = m.map_err(|e| e.to_string())?;
        let name = m.location.to_string();
        if valid_object(&name) {
            out.push(StoredBackup {
                name,
                size: m.size,
                modified: m.last_modified,
            });
        }
    }
    out.sort_by(|a, b| b.name.cmp(&a.name));
    Ok(out)
}

/// Deletes backups beyond the target's `keep`, oldest first.
pub async fn prune(s: &AppState, t: &Target) -> Result<(), String> {
    if t.keep <= 0 {
        return Ok(());
    }
    let all = list(s, t).await?;
    let store = store(s, t)?;
    for old in all.iter().skip(t.keep as usize) {
        store
            .delete(&Path::from(old.name.as_str()))
            .await
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub async fn delete(s: &AppState, t: &Target, name: &str) -> Result<(), String> {
    if !valid_object(name) {
        return Err("invalid backup name".into());
    }
    store(s, t)?
        .delete(&Path::from(name))
        .await
        .map_err(|e| e.to_string())
}

/// Writes and removes a small object, so a target is known to work before it is saved.
pub async fn probe(s: &AppState, t: &Target) -> Result<(), String> {
    let store = store(s, t)?;
    let path = Path::from(format!("work-backup-probe-{}", Uuid::new_v4()));
    store
        .put(&path, bytes::Bytes::from_static(b"ok").into())
        .await
        .map_err(|e| format!("cannot write there: {e}"))?;
    store
        .delete(&path)
        .await
        .map_err(|e| format!("cannot delete there: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_stay_inside_and_names_are_ours() {
        for ok in ["default", "nightly", "a/b", "x.y-z_1"] {
            assert!(valid_folder(ok), "{ok}");
        }
        for bad in ["", "..", "a/../b", "/etc", "a//b", "a b", "./x"] {
            assert!(!valid_folder(bad), "{bad}");
        }
        assert!(valid_object("work-backup-20261211-020000.workbackup"));
        assert!(!valid_object("../work-backup-x.workbackup"));
        assert!(!valid_object("other.txt"));
    }
}
