//! Backups in the administration: the schedule, the targets, the history, backing up now,
//! downloading a backup and restoring one (from a target or an uploaded file). Instance
//! administrators only; every change is in the audit log.

use axum::{
    body::Body,
    extract::{DefaultBodyLimit, Path, State},
    http::{header, HeaderValue},
    response::Response,
    Json,
};
use chrono::{DateTime, Utc};
use futures_util::StreamExt;
use object_store::ObjectStoreExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::types::Json as SqlJson;
use tokio::io::AsyncWriteExt;
use utoipa::ToSchema;
use utoipa_axum::{
    router::{OpenApiRouter, UtoipaMethodRouterExt},
    routes,
};
use uuid::Uuid;

use super::{
    admin::{audit, require_admin},
    OkOut,
};
use crate::{
    error::{ApiError, ApiResult},
    security::auth::AuthUser,
    services::backup::{self, targets},
    state::AppState,
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(get_backups))
        .routes(routes!(put_schedule))
        .routes(routes!(create_target))
        .routes(routes!(update_target, delete_target))
        .routes(routes!(list_stored))
        .routes(routes!(download_stored, delete_stored))
        .routes(routes!(backup_now))
        .routes(routes!(restore_stored))
        // An uploaded backup may be large: no body limit on this one route (admins only).
        .routes(routes!(restore_upload).layer(DefaultBodyLimit::disable()))
}

fn bad(m: impl Into<String>) -> ApiError {
    ApiError::BadRequest(m.into())
}

#[derive(Serialize, ToSchema)]
pub struct TargetOut {
    pub id: Uuid,
    pub name: String,
    /// `local`, `s3` or `azure`
    pub kind: String,
    /// Folder (local); bucket, region, endpoint, prefix (s3); account, container, endpoint, prefix (azure).
    #[schema(value_type = Object)]
    pub config: Value,
    /// Access keys are stored (they are never shown).
    pub has_secret: bool,
    pub scheduled: bool,
    pub keep: i32,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct BackupRunOut {
    pub id: Uuid,
    /// `manual`, `scheduled` or `restore`
    pub kind: String,
    /// `running`, `completed` or `failed`
    pub status: String,
    pub target_id: Option<Uuid>,
    pub target_name: String,
    pub object_key: String,
    pub size_bytes: Option<i64>,
    pub tables: Option<i32>,
    pub files: Option<i32>,
    pub error: Option<String>,
    pub started_by: Option<Uuid>,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
}

#[derive(Serialize, ToSchema)]
pub struct BackupsOut {
    pub enabled: bool,
    /// Daily at this minute after midnight, UTC.
    pub at_minute: i32,
    pub next_run_at: Option<DateTime<Utc>>,
    pub targets: Vec<TargetOut>,
    pub runs: Vec<BackupRunOut>,
    /// Archives are encrypted (`WORK_BACKUP_KEY` is set).
    pub encrypted: bool,
    /// Access keys of targets can be stored (`WORK_ENCRYPTION_KEY` is set).
    pub secrets_available: bool,
    /// The scheduler runs in this process (`WORK_SCHEDULER`).
    pub scheduler: bool,
    /// The server directory local targets live in.
    pub backup_dir: String,
}

/// id, name, kind, config, has secret, scheduled, keep.
type TargetRow = (Uuid, String, String, SqlJson<Value>, bool, bool, i32);

async fn overview(s: &AppState) -> ApiResult<BackupsOut> {
    let (enabled, at_minute, next_run_at): (bool, i32, Option<DateTime<Utc>>) =
        sqlx::query_as("SELECT enabled, at_minute, next_run_at FROM backup_schedule")
            .fetch_one(&s.db)
            .await?;
    let rows: Vec<TargetRow> = sqlx::query_as(
        "SELECT id, name, kind, config, secret IS NOT NULL, scheduled, keep FROM backup_targets ORDER BY created_at",
    )
    .fetch_all(&s.db)
    .await?;
    let runs = sqlx::query_as(
        "SELECT id, kind, status, target_id, target_name, object_key, size_bytes, tables, files, error, started_by, started_at, finished_at
           FROM backup_runs ORDER BY started_at DESC LIMIT 50",
    )
    .fetch_all(&s.db)
    .await?;
    Ok(BackupsOut {
        enabled,
        at_minute,
        next_run_at,
        targets: rows
            .into_iter()
            .map(
                |(id, name, kind, SqlJson(config), has_secret, scheduled, keep)| TargetOut {
                    id,
                    name,
                    kind,
                    config,
                    has_secret,
                    scheduled,
                    keep,
                },
            )
            .collect(),
        runs,
        encrypted: s.config.backup_key.is_some(),
        secrets_available: s.config.encryption_key.is_some(),
        scheduler: s.config.scheduler,
        backup_dir: s.config.backup_dir.clone(),
    })
}

#[utoipa::path(get, operation_id = "getBackups", path = "/admin/backups", tag = "admin",
    responses((status = 200, body = BackupsOut), (status = 404)), security(("bearer" = [])))]
async fn get_backups(State(s): State<AppState>, user: AuthUser) -> ApiResult<Json<BackupsOut>> {
    require_admin(&s, &user).await?;
    Ok(Json(overview(&s).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct BackupScheduleBody {
    pub enabled: bool,
    /// Minutes after midnight, UTC (120 = 02:00 UTC).
    pub at_minute: i32,
}

#[utoipa::path(put, operation_id = "putBackupSchedule", path = "/admin/backups/schedule", tag = "admin",
    request_body = BackupScheduleBody, responses((status = 200, body = BackupsOut), (status = 400), (status = 404)), security(("bearer" = [])))]
async fn put_schedule(
    State(s): State<AppState>,
    user: AuthUser,
    Json(b): Json<BackupScheduleBody>,
) -> ApiResult<Json<BackupsOut>> {
    require_admin(&s, &user).await?;
    if !(0..1440).contains(&b.at_minute) {
        return Err(bad("at_minute must be 0 to 1439"));
    }
    let next = b.enabled.then(|| backup::next_run(b.at_minute, Utc::now()));
    sqlx::query(
        "UPDATE backup_schedule SET enabled = $1, at_minute = $2, next_run_at = $3, updated_at = now()",
    )
    .bind(b.enabled)
    .bind(b.at_minute)
    .bind(next)
    .execute(&s.db)
    .await?;
    audit(
        &s,
        user.id,
        "backup.schedule",
        None,
        json!({"enabled": b.enabled, "at_minute": b.at_minute}),
    )
    .await?;
    Ok(Json(overview(&s).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct TargetBody {
    pub name: String,
    /// `local`, `s3` or `azure`; fixed once created.
    pub kind: Option<String>,
    #[schema(value_type = Object)]
    pub config: Value,
    /// New access keys; leave out to keep the stored ones.
    pub secret: Option<targets::BackupSecret>,
    pub scheduled: Option<bool>,
    pub keep: Option<i32>,
}

const CONFIG_KEYS: &[&str] = &[
    "folder",
    "bucket",
    "region",
    "endpoint",
    "prefix",
    "account",
    "container",
];

fn check_config(kind: &str, cfg: &Value) -> ApiResult<Value> {
    let obj = cfg
        .as_object()
        .ok_or_else(|| bad("config must be an object"))?;
    let mut clean = serde_json::Map::new();
    for (k, v) in obj {
        if !CONFIG_KEYS.contains(&k.as_str()) {
            return Err(bad(format!("unknown setting {k}")));
        }
        let v = v
            .as_str()
            .ok_or_else(|| bad(format!("{k} must be text")))?
            .trim();
        if v.len() > 500 {
            return Err(bad(format!("{k} is too long")));
        }
        if !v.is_empty() {
            clean.insert(k.clone(), json!(v));
        }
    }
    let has = |k: &str| clean.contains_key(k);
    match kind {
        "local" => {
            let folder = clean
                .get("folder")
                .and_then(Value::as_str)
                .unwrap_or("default");
            if !targets::valid_folder(folder) {
                return Err(bad(
                    "the folder may use letters, digits, '-', '_', '.' and '/'",
                ));
            }
        }
        "s3" if !has("bucket") => return Err(bad("enter the bucket")),
        "azure" if !(has("account") && has("container")) => {
            return Err(bad("enter the storage account and container"))
        }
        "s3" | "azure" => {}
        _ => return Err(bad("kind must be local, s3 or azure")),
    }
    if let Some(e) = clean.get("endpoint").and_then(Value::as_str) {
        if !(e.starts_with("https://") || e.starts_with("http://")) {
            return Err(bad("the endpoint must be an http(s) address"));
        }
    }
    Ok(Value::Object(clean))
}

/// Adds a target after writing a test object there.
#[utoipa::path(post, operation_id = "createBackupTarget", path = "/admin/backups/targets", tag = "admin",
    request_body = TargetBody, responses((status = 200, body = BackupsOut), (status = 400), (status = 404)), security(("bearer" = [])))]
async fn create_target(
    State(s): State<AppState>,
    user: AuthUser,
    Json(b): Json<TargetBody>,
) -> ApiResult<Json<BackupsOut>> {
    require_admin(&s, &user).await?;
    crate::util::short(&b.name, 100, "name")?;
    let kind = b.kind.clone().unwrap_or_else(|| "local".into());
    let config = check_config(&kind, &b.config)?;
    let id = Uuid::new_v4();
    let secret = match &b.secret {
        Some(sec) if kind != "local" => Some(targets::seal(&s, id, sec).map_err(bad)?),
        _ => None,
    };
    let t = targets::Target {
        id,
        name: b.name.trim().to_owned(),
        kind: kind.clone(),
        config: SqlJson(config.clone()),
        secret: secret.clone(),
        keep: b.keep.unwrap_or(14),
    };
    if !(0..=1000).contains(&t.keep) {
        return Err(bad("keep 0 to 1000 backups"));
    }
    targets::probe(&s, &t)
        .await
        .map_err(|e| bad(format!("the target does not work: {e}")))?;
    sqlx::query(
        "INSERT INTO backup_targets (id, name, kind, config, secret, scheduled, keep, created_by) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(id)
    .bind(&t.name)
    .bind(&kind)
    .bind(SqlJson(config))
    .bind(secret)
    .bind(b.scheduled.unwrap_or(true))
    .bind(t.keep)
    .bind(user.id)
    .execute(&s.db)
    .await?;
    audit(
        &s,
        user.id,
        "backup.target.create",
        Some(t.name.clone()),
        json!({"kind": kind}),
    )
    .await?;
    Ok(Json(overview(&s).await?))
}

async fn target(s: &AppState, id: Uuid) -> ApiResult<targets::Target> {
    targets::load_one(s, id)
        .await
        .map_err(|e| ApiError::Internal(e.into()))?
        .ok_or(ApiError::NotFound)
}

#[utoipa::path(put, operation_id = "updateBackupTarget", path = "/admin/backups/targets/{id}", tag = "admin",
    params(("id" = Uuid, Path)), request_body = TargetBody, responses((status = 200, body = BackupsOut), (status = 400), (status = 404)), security(("bearer" = [])))]
async fn update_target(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<TargetBody>,
) -> ApiResult<Json<BackupsOut>> {
    require_admin(&s, &user).await?;
    let mut t = target(&s, id).await?;
    crate::util::short(&b.name, 100, "name")?;
    let config = check_config(&t.kind, &b.config)?;
    if let Some(sec) = &b.secret {
        if t.kind != "local" {
            t.secret = Some(targets::seal(&s, id, sec).map_err(bad)?);
        }
    }
    t.name = b.name.trim().to_owned();
    t.config = SqlJson(config);
    if let Some(k) = b.keep {
        if !(0..=1000).contains(&k) {
            return Err(bad("keep 0 to 1000 backups"));
        }
        t.keep = k;
    }
    targets::probe(&s, &t)
        .await
        .map_err(|e| bad(format!("the target does not work: {e}")))?;
    sqlx::query(
        "UPDATE backup_targets SET name = $2, config = $3, secret = $4, keep = $5, scheduled = COALESCE($6, scheduled) WHERE id = $1",
    )
    .bind(id)
    .bind(&t.name)
    .bind(&t.config)
    .bind(&t.secret)
    .bind(t.keep)
    .bind(b.scheduled)
    .execute(&s.db)
    .await?;
    audit(&s, user.id, "backup.target.update", Some(t.name), json!({})).await?;
    Ok(Json(overview(&s).await?))
}

/// Removes the target from the list; the backups stored there stay where they are.
#[utoipa::path(delete, operation_id = "deleteBackupTarget", path = "/admin/backups/targets/{id}", tag = "admin",
    params(("id" = Uuid, Path)), responses((status = 200, body = BackupsOut), (status = 404)), security(("bearer" = [])))]
async fn delete_target(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<BackupsOut>> {
    require_admin(&s, &user).await?;
    let t = target(&s, id).await?;
    sqlx::query("DELETE FROM backup_targets WHERE id = $1")
        .bind(id)
        .execute(&s.db)
        .await?;
    audit(&s, user.id, "backup.target.delete", Some(t.name), json!({})).await?;
    Ok(Json(overview(&s).await?))
}

#[utoipa::path(get, operation_id = "listStoredBackups", path = "/admin/backups/targets/{id}/stored", tag = "admin",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<targets::StoredBackup>), (status = 400), (status = 404)), security(("bearer" = [])))]
async fn list_stored(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<targets::StoredBackup>>> {
    require_admin(&s, &user).await?;
    let t = target(&s, id).await?;
    Ok(Json(targets::list(&s, &t).await.map_err(bad)?))
}

/// Downloads a stored backup, to keep a copy on one's own computer.
#[utoipa::path(get, operation_id = "downloadStoredBackup", path = "/admin/backups/targets/{id}/stored/{name}", tag = "admin",
    params(("id" = Uuid, Path), ("name" = String, Path)), responses((status = 200, description = "the archive"), (status = 400), (status = 404)), security(("bearer" = [])))]
async fn download_stored(
    State(s): State<AppState>,
    user: AuthUser,
    Path((id, name)): Path<(Uuid, String)>,
) -> ApiResult<Response> {
    require_admin(&s, &user).await?;
    if !targets::valid_object(&name) {
        return Err(ApiError::NotFound);
    }
    let t = target(&s, id).await?;
    let store = targets::store(&s, &t).map_err(bad)?;
    let got = store
        .get(&object_store::path::Path::from(name.as_str()))
        .await
        .map_err(|_| ApiError::NotFound)?;
    let size = got.meta.size;
    audit(
        &s,
        user.id,
        "backup.download",
        Some(name.clone()),
        json!({"target": t.name}),
    )
    .await?;
    let stream = got.into_stream().map(|r| r.map_err(std::io::Error::other));
    let mut resp = Response::new(Body::from_stream(stream));
    let h = resp.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    h.insert(header::CONTENT_LENGTH, HeaderValue::from(size));
    h.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&format!("attachment; filename=\"{name}\""))
            .map_err(|e| ApiError::Internal(Box::new(e)))?,
    );
    Ok(resp)
}

#[utoipa::path(delete, operation_id = "deleteStoredBackup", path = "/admin/backups/targets/{id}/stored/{name}", tag = "admin",
    params(("id" = Uuid, Path), ("name" = String, Path)), responses((status = 200, body = OkOut), (status = 400), (status = 404)), security(("bearer" = [])))]
async fn delete_stored(
    State(s): State<AppState>,
    user: AuthUser,
    Path((id, name)): Path<(Uuid, String)>,
) -> ApiResult<Json<OkOut>> {
    require_admin(&s, &user).await?;
    let t = target(&s, id).await?;
    targets::delete(&s, &t, &name).await.map_err(bad)?;
    audit(
        &s,
        user.id,
        "backup.delete",
        Some(name),
        json!({"target": t.name}),
    )
    .await?;
    Ok(Json(OkOut { ok: true }))
}

#[derive(Deserialize, ToSchema)]
pub struct BackupNowBody {
    /// Targets to write to; all of them when left out.
    pub target_ids: Option<Vec<Uuid>>,
}

/// Starts a backup in the background; follow it in the history.
#[utoipa::path(post, operation_id = "backupNow", path = "/admin/backups/run", tag = "admin",
    request_body = BackupNowBody, responses((status = 200, body = BackupsOut), (status = 400), (status = 404)), security(("bearer" = [])))]
async fn backup_now(
    State(s): State<AppState>,
    user: AuthUser,
    Json(b): Json<BackupNowBody>,
) -> ApiResult<Json<BackupsOut>> {
    require_admin(&s, &user).await?;
    let ids = match b.target_ids {
        Some(ids) => ids,
        None => sqlx::query_as::<_, (Uuid,)>("SELECT id FROM backup_targets")
            .fetch_all(&s.db)
            .await?
            .into_iter()
            .map(|r| r.0)
            .collect(),
    };
    backup::run_backup(&s, "manual", Some(user.id), &ids)
        .await
        .map_err(bad)?;
    audit(&s, user.id, "backup.run", None, json!({"targets": ids})).await?;
    Ok(Json(overview(&s).await?))
}

/// What must be typed to restore: it replaces everything.
const CONFIRM: &str = "RESTORE";

#[derive(Deserialize, ToSchema)]
pub struct RestoreBody {
    pub target_id: Uuid,
    pub name: String,
    /// Must be `RESTORE`.
    pub confirm: String,
}

/// Restores in the background: all data is replaced by the backup's. Follow it in the history;
/// afterwards everybody signs in again with the accounts of the backup.
fn start_restore(s: &AppState, actor: Uuid, source: String, path: std::path::PathBuf, run: Uuid) {
    let state = s.clone();
    tokio::spawn(async move {
        let outcome = backup::restore_archive(&state, &path).await;
        let _ = std::fs::remove_file(&path);
        let ok = outcome.is_ok();
        backup::finish_run(&state, run, &source, outcome).await;
        if ok {
            // The audit log was replaced with the backup's: record the restore in it again.
            let _ = sqlx::query(
                "INSERT INTO admin_audit (actor, action, target, detail) SELECT $1, 'backup.restore', $2, '{}'::jsonb WHERE EXISTS (SELECT 1 FROM users WHERE id = $1)",
            )
            .bind(actor)
            .bind(&source)
            .execute(&state.db)
            .await;
        }
    });
}

async fn restore_run(
    s: &AppState,
    actor: Uuid,
    target: Option<&targets::Target>,
    name: &str,
) -> ApiResult<Uuid> {
    let (running,): (bool,) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM backup_runs WHERE kind = 'restore' AND status = 'running' AND started_at > now() - interval '6 hours')",
    )
    .fetch_one(&s.db)
    .await?;
    if running {
        return Err(ApiError::Conflict);
    }
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO backup_runs (id, kind, target_id, target_name, object_key, started_by) VALUES ($1,'restore',$2,$3,$4,$5)",
    )
    .bind(id)
    .bind(target.map(|t| t.id))
    .bind(target.map(|t| t.name.clone()).unwrap_or_else(|| "upload".into()))
    .bind(name)
    .bind(actor)
    .execute(&s.db)
    .await?;
    Ok(id)
}

#[utoipa::path(post, operation_id = "restoreStoredBackup", path = "/admin/backups/restore", tag = "admin",
    request_body = RestoreBody, responses((status = 200, body = BackupsOut), (status = 400), (status = 404), (status = 409)), security(("bearer" = [])))]
async fn restore_stored(
    State(s): State<AppState>,
    user: AuthUser,
    Json(b): Json<RestoreBody>,
) -> ApiResult<Json<BackupsOut>> {
    require_admin(&s, &user).await?;
    if b.confirm != CONFIRM {
        return Err(bad("type RESTORE to confirm"));
    }
    if !targets::valid_object(&b.name) {
        return Err(bad("invalid backup name"));
    }
    let t = target(&s, b.target_id).await?;
    let path = backup::work_dir(&s)
        .map_err(bad)?
        .join(format!("{}.restore", Uuid::new_v4()));
    targets::download(&s, &t, &b.name, &path)
        .await
        .map_err(bad)?;
    // Checked before anything happens: the right key, a whole archive, the same version.
    if let Err(e) = check(&s, &path).await {
        let _ = std::fs::remove_file(&path);
        return Err(bad(e));
    }
    audit(
        &s,
        user.id,
        "backup.restore.start",
        Some(b.name.clone()),
        json!({"target": t.name}),
    )
    .await?;
    let run = restore_run(&s, user.id, Some(&t), &b.name).await?;
    start_restore(&s, user.id, b.name, path, run);
    Ok(Json(overview(&s).await?))
}

async fn check(s: &AppState, path: &std::path::Path) -> Result<(), String> {
    let m = backup::read_manifest(path, s.config.backup_key.as_ref())?;
    let (current,): (Option<i64>,) =
        sqlx::query_as("SELECT max(version) FROM _sqlx_migrations WHERE success")
            .fetch_one(&s.db)
            .await
            .map_err(|e| e.to_string())?;
    if Some(m.migration) != current {
        return Err(format!(
            "the backup was made by version {} with another database version; restore it into that version, then update",
            m.version
        ));
    }
    Ok(())
}

/// Restores an uploaded backup file (the raw archive as the request body).
#[utoipa::path(post, operation_id = "restoreUploadedBackup", path = "/admin/backups/restore-upload/{confirm}", tag = "admin",
    params(("confirm" = String, Path, description = "Must be `RESTORE`")),
    request_body(content = Vec<u8>, content_type = "application/octet-stream"),
    responses((status = 200, body = BackupsOut), (status = 400), (status = 404), (status = 409)), security(("bearer" = [])))]
async fn restore_upload(
    State(s): State<AppState>,
    user: AuthUser,
    Path(confirm): Path<String>,
    body: Body,
) -> ApiResult<Json<BackupsOut>> {
    require_admin(&s, &user).await?;
    if confirm != CONFIRM {
        return Err(bad("type RESTORE to confirm"));
    }
    let path = backup::work_dir(&s)
        .map_err(bad)?
        .join(format!("{}.restore", Uuid::new_v4()));
    let written = async {
        let mut out = tokio::fs::File::create(&path)
            .await
            .map_err(|e| e.to_string())?;
        let mut stream = body.into_data_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| e.to_string())?;
            out.write_all(&chunk).await.map_err(|e| e.to_string())?;
        }
        out.flush().await.map_err(|e| e.to_string())?;
        check(&s, &path).await
    }
    .await;
    if let Err(e) = written {
        let _ = std::fs::remove_file(&path);
        return Err(bad(e));
    }
    audit(
        &s,
        user.id,
        "backup.restore.start",
        Some("upload".into()),
        json!({}),
    )
    .await?;
    let run = restore_run(&s, user.id, None, "upload").await?;
    start_restore(&s, user.id, "upload".into(), path, run);
    Ok(Json(overview(&s).await?))
}
