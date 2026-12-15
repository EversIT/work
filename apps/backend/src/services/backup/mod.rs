//! Backups of the whole instance, and restoring one.
//!
//! A backup is one archive (see `archive`): every table of the database, read in a single
//! repeatable-read snapshot, so it is consistent even while people work, plus every stored file.
//! It is put together in the backup directory and then copied to each target: a folder there, an
//! S3-compatible bucket or an Azure Blob container. Older backups beyond a target's `keep` are
//! deleted afterwards.
//!
//! A restore replaces all data in one transaction: foreign keys are set aside, every table is
//! emptied and loaded, the keys are put back (which checks the data), and only then is it
//! committed. If anything fails, nothing has changed. Files are written back first; they are named
//! by id, so writing them again is harmless. The backup tables themselves are left alone, so the
//! way back is never lost. A backup only restores into the same database version it was made by.

pub mod archive;
pub mod targets;

use std::{
    io::{BufReader, BufWriter, Write},
    path::{Path as FsPath, PathBuf},
    time::Duration as StdDuration,
};

use chrono::{DateTime, Duration, Timelike, Utc};
use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use self::archive::{Opener, Record, Sealer};
use crate::state::AppState;

pub const FORMAT: u32 = 1;
/// Tables a restore must not touch: the migrations, and the backups' own settings and history.
fn excluded(table: &str) -> bool {
    table == "_sqlx_migrations" || table.starts_with("backup_")
}

#[derive(Serialize, Deserialize)]
pub struct TableInfo {
    pub name: String,
    pub columns: Vec<String>,
}

#[derive(Serialize, Deserialize)]
pub struct Manifest {
    pub format: u32,
    pub created_at: DateTime<Utc>,
    /// The application version that wrote it.
    pub version: String,
    /// The newest database migration applied; a restore needs the same.
    pub migration: i64,
    pub tables: Vec<TableInfo>,
    pub sequences: Vec<(String, i64)>,
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Summary {
    pub tables: i32,
    pub files: i32,
    pub size: i64,
}

fn quote(ident: &str) -> String {
    format!("\"{}\"", ident.replace('"', "\"\""))
}

/// A table as named in the manifest: `cards` in `public`, `assets.objects` in another schema.
fn quote_table(name: &str) -> String {
    match name.split_once('.') {
        Some((schema, table)) if SCHEMAS.contains(&schema) => {
            format!("{}.{}", quote(schema), quote(table))
        }
        _ => quote(name),
    }
}

/// The database schemas a backup holds: the application's, and the asset store's.
const SCHEMAS: &[&str] = &["public", "assets"];

async fn current_migration(db: &sqlx::PgPool) -> Result<i64, String> {
    let (v,): (Option<i64>,) =
        sqlx::query_as("SELECT max(version) FROM _sqlx_migrations WHERE success")
            .fetch_one(db)
            .await
            .map_err(|e| e.to_string())?;
    Ok(v.unwrap_or(0))
}

/// The tables of the instance and their columns (generated columns are left out: they are
/// computed again on load).
async fn tables_of(conn: &mut sqlx::PgConnection) -> Result<Vec<TableInfo>, sqlx::Error> {
    let rows: Vec<(String, Vec<String>)> = sqlx::query_as(
        "SELECT CASE WHEN n.nspname = 'public' THEN c.relname::text ELSE n.nspname || '.' || c.relname END AS name,
                array_agg(a.attname::text ORDER BY a.attnum)
           FROM pg_class c
           JOIN pg_namespace n ON n.oid = c.relnamespace AND n.nspname = ANY($1)
           JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum > 0 AND NOT a.attisdropped AND a.attgenerated = ''
          WHERE c.relkind IN ('r','p')
          GROUP BY n.nspname, c.relname ORDER BY 1",
    )
    .bind(SCHEMAS)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .filter(|(n, _)| !excluded(n))
        .map(|(name, columns)| TableInfo { name, columns })
        .collect())
}

/// Writes a complete backup to `path`.
pub async fn create_archive(s: &AppState, path: &FsPath) -> Result<Summary, String> {
    let err = |e: &dyn std::fmt::Display| e.to_string();
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let sealer =
        Sealer::new(BufWriter::new(file), s.config.backup_key.as_ref()).map_err(|e| err(&e))?;
    let mut gz = GzEncoder::new(sealer, Compression::default());
    let migration = current_migration(&s.db).await?;

    let mut conn = s.db.acquire().await.map_err(|e| err(&e))?;
    sqlx::query("BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *conn)
        .await
        .map_err(|e| err(&e))?;
    let result = async {
        let tables = tables_of(&mut conn).await.map_err(|e| err(&e))?;
        let sequences: Vec<(String, Option<i64>)> = sqlx::query_as(
            "SELECT sequencename::text, last_value FROM pg_sequences WHERE schemaname = 'public'",
        )
        .fetch_all(&mut *conn)
        .await
        .map_err(|e| err(&e))?;
        let manifest = Manifest {
            format: FORMAT,
            created_at: Utc::now(),
            version: s.config.version.clone(),
            migration,
            tables,
            sequences: sequences
                .into_iter()
                .filter_map(|(n, v)| v.map(|v| (n, v)))
                .collect(),
        };
        let json = serde_json::to_vec(&manifest).map_err(|e| err(&e))?;
        archive::write_manifest(&mut gz, &json).map_err(|e| err(&e))?;

        let mut summary = Summary::default();
        // Files first: a restore writes them back before it touches the database.
        let keys: Vec<(String,)> = sqlx::query_as(
            "SELECT storage_key FROM files UNION SELECT storage_key FROM extension_packages",
        )
        .fetch_all(&mut *conn)
        .await
        .map_err(|e| err(&e))?;
        for (key,) in keys {
            let Ok(id) = Uuid::parse_str(&key) else {
                continue;
            };
            match s.storage.get(id).await {
                Ok(bytes) => {
                    archive::write_file(&mut gz, &key, &bytes).map_err(|e| err(&e))?;
                    summary.files += 1;
                }
                // A file already gone stays gone; its row is backed up as it is.
                Err(crate::error::ApiError::NotFound) => {
                    tracing::warn!(%key, "stored file missing; not in the backup")
                }
                Err(e) => return Err(format!("reading stored file {key}: {e}")),
            }
        }
        for t in &manifest.tables {
            archive::begin_table(&mut gz, &t.name).map_err(|e| err(&e))?;
            let cols: Vec<String> = t.columns.iter().map(|c| quote(c)).collect();
            let sql = format!(
                "COPY {} ({}) TO STDOUT",
                quote_table(&t.name),
                cols.join(",")
            );
            let mut stream = conn.copy_out_raw(&sql).await.map_err(|e| err(&e))?;
            while let Some(chunk) = stream.next().await {
                let chunk = chunk.map_err(|e| err(&e))?;
                archive::table_data(&mut gz, &chunk).map_err(|e| err(&e))?;
            }
            drop(stream);
            archive::end_table(&mut gz).map_err(|e| err(&e))?;
            summary.tables += 1;
        }
        archive::end(&mut gz).map_err(|e| err(&e))?;
        Ok(summary)
    }
    .await;
    let _ = sqlx::query("ROLLBACK").execute(&mut *conn).await;
    let mut summary = result?;
    let sealer = gz.finish().map_err(|e| err(&e))?;
    let mut out = sealer.finish().map_err(|e| err(&e))?;
    out.flush().map_err(|e| err(&e))?;
    drop(out);
    summary.size = std::fs::metadata(path).map(|m| m.len() as i64).unwrap_or(0);
    Ok(summary)
}

/// Reads only the manifest, to check a backup before restoring it.
pub fn read_manifest(path: &FsPath, key: Option<&[u8; 32]>) -> Result<Manifest, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut r = GzDecoder::new(Opener::new(BufReader::new(file), key).map_err(|e| e.to_string())?);
    match archive::read_record(&mut r).map_err(|e| e.to_string())? {
        Record::Manifest(json) => {
            let m: Manifest = serde_json::from_slice(&json).map_err(|_| "damaged backup")?;
            if m.format != FORMAT {
                return Err(format!("unknown backup format {}", m.format));
            }
            Ok(m)
        }
        _ => Err("damaged backup: no manifest".into()),
    }
}

/// Replaces all data with the backup at `path`. Atomic: on any error nothing has changed.
pub async fn restore_archive(s: &AppState, path: &FsPath) -> Result<Summary, String> {
    let err = |e: &dyn std::fmt::Display| e.to_string();
    let manifest = read_manifest(path, s.config.backup_key.as_ref())?;
    let migration = current_migration(&s.db).await?;
    if manifest.migration != migration {
        return Err(format!(
            "the backup was made by database version {} and this instance is at {}; restore it into the version that made it (version {}), then update",
            manifest.migration, migration, manifest.version
        ));
    }
    let file = std::fs::File::open(path).map_err(|e| err(&e))?;
    let mut r = GzDecoder::new(
        Opener::new(BufReader::new(file), s.config.backup_key.as_ref()).map_err(|e| err(&e))?,
    );
    let _ = archive::read_record(&mut r).map_err(|e| err(&e))?; // the manifest, read above
    let mut summary = Summary::default();

    // Files: written back before the data that points at them.
    let mut next = archive::read_record(&mut r).map_err(|e| err(&e))?;
    while let Record::File { name, data } = next {
        let id = Uuid::parse_str(&name).map_err(|_| "damaged backup: bad file name")?;
        s.storage
            .restore(id, data.into())
            .await
            .map_err(|e| format!("writing file {name}: {e}"))?;
        summary.files += 1;
        next = archive::read_record(&mut r).map_err(|e| err(&e))?;
    }

    let mut tx = s.db.begin().await.map_err(|e| err(&e))?;
    let current = tables_of(&mut tx).await.map_err(|e| err(&e))?;
    // Foreign keys aside: tables load in any order, and rows may point at each other.
    let fks: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT conrelid::regclass::text, conname::text, pg_get_constraintdef(oid)
           FROM pg_constraint WHERE contype = 'f'
            AND connamespace IN (SELECT oid FROM pg_namespace WHERE nspname = ANY($1))",
    )
    .bind(SCHEMAS)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| err(&e))?;
    for (table, name, _) in &fks {
        // `table` is regclass text: already quoted where needed.
        let sql = format!("ALTER TABLE {table} DROP CONSTRAINT {}", quote(name));
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(&mut *tx)
            .await
            .map_err(|e| err(&e))?;
    }
    if !current.is_empty() {
        let all: Vec<String> = current.iter().map(|t| quote_table(&t.name)).collect();
        let sql = format!("TRUNCATE {}", all.join(", "));
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(&mut *tx)
            .await
            .map_err(|e| err(&e))?;
    }
    loop {
        match next {
            Record::Table(name) => {
                // Names come from the file: only tables and columns that exist here are used.
                let have = current.iter().find(|t| t.name == name).ok_or_else(|| {
                    format!("the backup has a table this instance does not: {name}")
                })?;
                let wanted = manifest
                    .tables
                    .iter()
                    .find(|t| t.name == name)
                    .ok_or("damaged backup: table not in the manifest")?;
                if let Some(c) = wanted.columns.iter().find(|c| !have.columns.contains(c)) {
                    return Err(format!("column {name}.{c} does not exist here"));
                }
                let cols: Vec<String> = wanted.columns.iter().map(|c| quote(c)).collect();
                let sql = format!(
                    "COPY {} ({}) FROM STDIN",
                    quote_table(&name),
                    cols.join(",")
                );
                let mut copy = tx.copy_in_raw(&sql).await.map_err(|e| err(&e))?;
                loop {
                    match archive::read_record(&mut r) {
                        Ok(Record::Data(d)) => {
                            copy.send(d).await.map_err(|e| err(&e))?;
                        }
                        Ok(Record::EndTable) => break,
                        Ok(_) => {
                            let _ = copy.abort("damaged backup").await;
                            return Err("damaged backup: table data out of order".into());
                        }
                        Err(e) => {
                            let _ = copy.abort("damaged backup").await;
                            return Err(e.to_string());
                        }
                    }
                }
                copy.finish()
                    .await
                    .map_err(|e| format!("loading {name}: {e}"))?;
                summary.tables += 1;
            }
            Record::End => break,
            _ => return Err("damaged backup: unexpected record".into()),
        }
        next = archive::read_record(&mut r).map_err(|e| err(&e))?;
    }
    // The backup history stays; who started a run may not exist in the restored data.
    for sql in [
        "UPDATE backup_runs SET started_by = NULL WHERE started_by IS NOT NULL AND started_by NOT IN (SELECT id FROM users)",
        "UPDATE backup_targets SET created_by = NULL WHERE created_by IS NOT NULL AND created_by NOT IN (SELECT id FROM users)",
    ] {
        sqlx::query(sql)
            .execute(&mut *tx)
            .await
            .map_err(|e| err(&e))?;
    }
    for (table, name, def) in &fks {
        let sql = format!("ALTER TABLE {table} ADD CONSTRAINT {} {def}", quote(name));
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(&mut *tx)
            .await
            .map_err(|e| format!("the restored data does not fit together ({name}): {e}"))?;
    }
    for (seq, value) in &manifest.sequences {
        let exists: Option<(i32,)> = sqlx::query_as(
            "SELECT 1 FROM pg_sequences WHERE schemaname = 'public' AND sequencename = $1",
        )
        .bind(seq)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| err(&e))?;
        if exists.is_some() {
            sqlx::query("SELECT setval(format('%I', $1::text), $2)")
                .bind(seq)
                .bind(value)
                .execute(&mut *tx)
                .await
                .map_err(|e| err(&e))?;
        }
    }
    tx.commit().await.map_err(|e| err(&e))?;
    summary.size = std::fs::metadata(path).map(|m| m.len() as i64).unwrap_or(0);
    Ok(summary)
}

// ---- runs -------------------------------------------------------------------------------------

/// The directory archives are put together in.
pub fn work_dir(s: &AppState) -> Result<PathBuf, String> {
    let dir = PathBuf::from(&s.config.backup_dir).join(".work");
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(dir)
}

/// `work-backup-20261211-020000.workbackup`; names sort by time.
pub fn object_name(at: DateTime<Utc>) -> String {
    format!("work-backup-{}.workbackup", at.format("%Y%m%d-%H%M%S"))
}

/// Makes one archive and copies it to each target, recording a run per target.
pub async fn run_backup(
    s: &AppState,
    kind: &'static str,
    actor: Option<Uuid>,
    target_ids: &[Uuid],
) -> Result<Vec<Uuid>, String> {
    let list = targets::load(s, target_ids).await?;
    if list.is_empty() {
        return Err("no backup target".into());
    }
    let mut runs = vec![];
    for t in &list {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO backup_runs (id, kind, target_id, target_name, started_by) VALUES ($1,$2,$3,$4,$5)",
        )
        .bind(id)
        .bind(kind)
        .bind(t.id)
        .bind(&t.name)
        .bind(actor)
        .execute(&s.db)
        .await
        .map_err(|e| e.to_string())?;
        runs.push((id, t.clone()));
    }
    let ids = runs.iter().map(|r| r.0).collect();
    let state = s.clone();
    tokio::spawn(async move {
        let name = object_name(Utc::now());
        let made = async {
            let path = work_dir(&state)?.join(format!("{}.part", Uuid::new_v4()));
            let summary = create_archive(&state, &path).await;
            summary.map(|s| (path, s)).map_err(|e| e.to_string())
        }
        .await;
        for (run, target) in runs {
            let outcome = match &made {
                Ok((path, summary)) => targets::upload(&state, &target, path, &name)
                    .await
                    .map(|()| *summary),
                Err(e) => Err(e.clone()),
            };
            finish_run(&state, run, &name, outcome).await;
            if made.is_ok() {
                if let Err(e) = targets::prune(&state, &target).await {
                    tracing::warn!(error = %e, target = %target.name, "old backups not pruned");
                }
            }
        }
        if let Ok((path, _)) = made {
            let _ = std::fs::remove_file(path);
        }
    });
    Ok(ids)
}

pub async fn finish_run(s: &AppState, run: Uuid, object: &str, outcome: Result<Summary, String>) {
    let (status, error, summary) = match outcome {
        Ok(sm) => ("completed", None, sm),
        Err(e) => {
            tracing::warn!(error = %e, %run, "backup run failed");
            ("failed", Some(e), Summary::default())
        }
    };
    let res = sqlx::query(
        "UPDATE backup_runs SET status = $2, error = $3, object_key = $4, size_bytes = $5, tables = $6, files = $7, finished_at = now()
          WHERE id = $1",
    )
    .bind(run)
    .bind(status)
    .bind(error.map(|e| e.chars().take(2000).collect::<String>()))
    .bind(object)
    .bind((status == "completed").then_some(summary.size))
    .bind((status == "completed").then_some(summary.tables))
    .bind((status == "completed").then_some(summary.files))
    .execute(&s.db)
    .await;
    if let Err(e) = res {
        tracing::warn!(error = %e, %run, "backup run not recorded");
    }
}

// ---- schedule ---------------------------------------------------------------------------------

/// The next time of day `at_minute` (UTC) after `now`.
pub fn next_run(at_minute: i32, now: DateTime<Utc>) -> DateTime<Utc> {
    let midnight = now
        .with_hour(0)
        .and_then(|t| t.with_minute(0))
        .and_then(|t| t.with_second(0))
        .and_then(|t| t.with_nanosecond(0))
        .expect("midnight exists in UTC");
    let today = midnight + Duration::minutes(i64::from(at_minute));
    if today > now {
        today
    } else {
        today + Duration::days(1)
    }
}

const LOCK_KEY: i64 = 0x7767_6b5f_6261_636b; // "wgk_back"

pub async fn run(state: AppState) {
    tokio::time::sleep(StdDuration::from_secs(15)).await;
    loop {
        if let Err(e) = tick(&state).await {
            tracing::warn!(error = %e, "backup schedule tick failed");
        }
        tokio::time::sleep(StdDuration::from_secs(60)).await;
    }
}

/// Starts the scheduled backup when it is due. The due time moves on first, under a lock, so
/// several instances start it once.
pub async fn tick(s: &AppState) -> Result<(), sqlx::Error> {
    let mut tx = s.db.begin().await?;
    let (locked,): (bool,) = sqlx::query_as("SELECT pg_try_advisory_xact_lock($1)")
        .bind(LOCK_KEY)
        .fetch_one(&mut *tx)
        .await?;
    if !locked {
        return Ok(());
    }
    let (enabled, at_minute, next): (bool, i32, Option<DateTime<Utc>>) =
        sqlx::query_as("SELECT enabled, at_minute, next_run_at FROM backup_schedule")
            .fetch_one(&mut *tx)
            .await?;
    let now = Utc::now();
    if !enabled {
        return Ok(());
    }
    let due = next.is_some_and(|n| n <= now);
    if next.is_none() || due {
        sqlx::query("UPDATE backup_schedule SET next_run_at = $1")
            .bind(next_run(at_minute, now))
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    if due {
        let ids: Vec<(Uuid,)> = sqlx::query_as("SELECT id FROM backup_targets WHERE scheduled")
            .fetch_all(&s.db)
            .await?;
        let ids: Vec<Uuid> = ids.into_iter().map(|r| r.0).collect();
        if !ids.is_empty() {
            if let Err(e) = run_backup(s, "scheduled", None, &ids).await {
                tracing::warn!(error = %e, "scheduled backup not started");
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn the_next_run_is_today_or_tomorrow() {
        let now = Utc.with_ymd_and_hms(2026, 12, 11, 1, 30, 0).unwrap();
        assert_eq!(
            next_run(120, now),
            Utc.with_ymd_and_hms(2026, 12, 11, 2, 0, 0).unwrap()
        );
        assert_eq!(
            next_run(60, now),
            Utc.with_ymd_and_hms(2026, 12, 12, 1, 0, 0).unwrap()
        );
        assert_eq!(
            next_run(90, now),
            Utc.with_ymd_and_hms(2026, 12, 12, 1, 30, 0).unwrap()
        );
    }

    #[test]
    fn names_sort_by_time_and_identifiers_are_quoted() {
        let a = object_name(Utc.with_ymd_and_hms(2026, 1, 2, 3, 4, 5).unwrap());
        assert_eq!(a, "work-backup-20260102-030405.workbackup");
        assert_eq!(quote(r#"we"ird"#), r#""we""ird""#);
        assert!(excluded("backup_runs") && excluded("_sqlx_migrations") && !excluded("users"));
    }
}
