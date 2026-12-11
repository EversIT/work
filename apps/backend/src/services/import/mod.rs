//! Imports from Jira and Confluence.
//!
//! An import is a job (`import_jobs`) that the worker below runs in phases. After every step it
//! writes where it got to (phase and cursor), so a paused, failed or crashed import continues
//! where it stopped, on any instance. What a phase does lives in the importer of its source;
//! this module holds what all of them share: the options, the credentials, the report and the
//! bookkeeping that makes a second run update instead of duplicate (`import_ids`), and the raw
//! archive of everything read (`import_raw`), so nothing the source had is lost.

pub mod atlassian;

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use utoipa::ToSchema;
use uuid::Uuid;

use self::atlassian::{Auth, Client, Connect, ImportError, Product};
use crate::{
    error::{ApiError, ApiResult},
    services::integrations::{decrypt, encrypt},
    state::AppState,
};

/// How an import runs. Everything has a default; an admin can change it per import.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    /// Parallel requests to the source (1-16).
    pub concurrency: u32,
    /// Requests per second to the source (1-100); `429` answers slow it down further.
    pub requests_per_second: u32,
    /// Items per request (10-100).
    pub batch_size: u32,
    /// Larger attachments are skipped and reported (1 MB - 10 GB).
    pub max_attachment_mb: u32,
    /// Imported attachments do not count against people's upload limit.
    pub skip_upload_quota: bool,
    /// Also import archived projects/spaces and trashed content.
    pub include_archived: bool,
    /// Page versions to keep per page; 0 keeps all.
    pub page_history: u32,
    /// Which projects (Jira) or spaces (Confluence) to import, by key. Empty: none chosen yet.
    pub selection: Vec<String>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            concurrency: 4,
            requests_per_second: 10,
            batch_size: 100,
            max_attachment_mb: 1024,
            skip_upload_quota: true,
            include_archived: true,
            page_history: 0,
            selection: vec![],
        }
    }
}

impl Options {
    pub fn check(&self) -> Result<(), String> {
        let within = |v: u32, lo: u32, hi: u32, name: &str| {
            if (lo..=hi).contains(&v) {
                Ok(())
            } else {
                Err(format!("{name} must be {lo}-{hi}"))
            }
        };
        within(self.concurrency, 1, 16, "concurrency")?;
        within(self.requests_per_second, 1, 100, "requests_per_second")?;
        within(self.batch_size, 10, 100, "batch_size")?;
        within(self.max_attachment_mb, 1, 10_240, "max_attachment_mb")?;
        within(self.page_history, 0, 100_000, "page_history")?;
        if self.selection.len() > 5_000 {
            return Err("selection is too long".into());
        }
        if self
            .selection
            .iter()
            .any(|k| k.is_empty() || k.len() > 255 || k.chars().any(char::is_control))
        {
            return Err("selection holds an invalid key".into());
        }
        Ok(())
    }
}

// ---- credentials ---------------------------------------------------------------------------

/// What is stored (encrypted) for a job: everything needed to sign in again.
#[derive(Serialize, Deserialize)]
pub struct Secret {
    pub email: Option<String>,
    pub token: String,
}

/// The last characters of a token, so a person can tell which one a job uses.
pub fn hint(token: &str) -> String {
    let chars: Vec<char> = token.chars().collect();
    let tail: String = chars[chars.len().saturating_sub(4)..].iter().collect();
    format!("…{tail}")
}

/// Encrypts the credentials, bound to the job (they cannot be moved to another job).
pub fn seal(s: &AppState, job: Uuid, secret: &Secret) -> ApiResult<Vec<u8>> {
    let key = s.config.encryption_key.ok_or_else(|| {
        ApiError::Unavailable("imports need WORK_ENCRYPTION_KEY to keep the credentials safe")
    })?;
    let plain = serde_json::to_vec(secret).map_err(|e| ApiError::Internal(Box::new(e)))?;
    Ok(encrypt(&key, job.as_bytes(), &plain))
}

pub fn open(s: &AppState, job: Uuid, sealed: &[u8]) -> Option<Secret> {
    let key = s.config.encryption_key?;
    serde_json::from_slice(&decrypt(&key, job.as_bytes(), sealed)?).ok()
}

// ---- jobs ----------------------------------------------------------------------------------

// The Jira and Confluence importers (the following changes) use these.
#[allow(dead_code)]
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Job {
    pub id: Uuid,
    pub source: String,
    pub flavor: String,
    pub base_url: String,
    pub source_key: String,
    pub auth_kind: String,
    pub secret: Option<Vec<u8>>,
    pub target_project_id: Uuid,
    pub status: String,
    pub dry_run: bool,
    pub phase: String,
    pub cursor: sqlx::types::Json<Value>,
    pub options: sqlx::types::Json<Value>,
    pub counts: sqlx::types::Json<Value>,
}

impl Job {
    pub fn product(&self) -> Product {
        if self.source == "jira" {
            Product::Jira
        } else {
            Product::Confluence
        }
    }

    pub fn options(&self) -> Options {
        serde_json::from_value(self.options.0.clone()).unwrap_or_default()
    }
}

pub async fn load(s: &AppState, id: Uuid) -> Result<Option<Job>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, source, flavor, base_url, source_key, auth_kind, secret, target_project_id, status,
                dry_run, phase, cursor, options, counts
           FROM import_jobs WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&s.db)
    .await
}

/// Signs in to the source with the job's credentials.
pub async fn client_for(s: &AppState, job: &Job) -> Result<Client, ImportError> {
    let secret = job
        .secret
        .as_deref()
        .and_then(|sealed| open(s, job.id, sealed))
        .ok_or(ImportError::Auth)?;
    let auth = match (job.auth_kind.as_str(), secret.email) {
        ("basic", Some(email)) => Auth::Basic {
            email,
            token: secret.token,
        },
        _ => Auth::Bearer(secret.token),
    };
    Client::connect(Connect {
        product: job.product(),
        site: &job.base_url,
        auth,
        allow_private: s.config.import_allow_private,
        allow_http: s.config.import_allow_http,
        requests_per_second: job.options().requests_per_second,
    })
    .await
}

// ---- the report ----------------------------------------------------------------------------

/// Problems kept per job; beyond that only the count grows.
const MAX_PROBLEMS: i64 = 100_000;

// The Jira and Confluence importers (the following changes) use these.
#[allow(dead_code)]
#[derive(Clone, Copy)]
pub enum Severity {
    Info,
    Warning,
    Error,
}

/// Notes something that was not taken over exactly. The report lists these.
pub async fn problem(
    s: &AppState,
    job: Uuid,
    severity: Severity,
    kind: &str,
    source_id: &str,
    message: &str,
) -> Result<(), sqlx::Error> {
    let severity = match severity {
        Severity::Info => "info",
        Severity::Warning => "warning",
        Severity::Error => "error",
    };
    sqlx::query(
        "INSERT INTO import_problems (job_id, severity, kind, source_id, message)
         SELECT $1, $2, $3, $4, $5
          WHERE (SELECT count(*) FROM import_problems WHERE job_id = $1) < $6",
    )
    .bind(job)
    .bind(severity)
    .bind(kind)
    .bind(truncate(source_id, 500))
    .bind(truncate(message, 2000))
    .bind(MAX_PROBLEMS)
    .execute(&s.db)
    .await?;
    sqlx::query(
        "UPDATE import_jobs SET counts = jsonb_set(counts, '{problems}',
                to_jsonb(COALESCE((counts->>'problems')::bigint, 0) + 1)) WHERE id = $1",
    )
    .bind(job)
    .execute(&s.db)
    .await?;
    Ok(())
}

fn truncate(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

/// Keeps a source object exactly as it was read.
// The Jira and Confluence importers (the following changes) use these.
#[allow(dead_code)]
pub async fn keep_raw(
    s: &AppState,
    source_key: &str,
    kind: &str,
    source_id: &str,
    payload: &Value,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO import_raw (source_key, kind, source_id, payload) VALUES ($1,$2,$3,$4)
         ON CONFLICT (source_key, kind, source_id) DO UPDATE SET payload = EXCLUDED.payload, fetched_at = now()",
    )
    .bind(source_key)
    .bind(kind)
    .bind(source_id)
    .bind(payload)
    .execute(&s.db)
    .await
    .map(|_| ())
}

/// What a source object became here, if it was imported before (by any job of the same source).
// The Jira and Confluence importers (the following changes) use these.
#[allow(dead_code)]
pub async fn mapped(
    s: &AppState,
    source_key: &str,
    kind: &str,
    source_id: &str,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT target_id FROM import_ids WHERE source_key = $1 AND kind = $2 AND source_id = $3",
    )
    .bind(source_key)
    .bind(kind)
    .bind(source_id)
    .fetch_optional(&s.db)
    .await
}

// The Jira and Confluence importers (the following changes) use these.
#[allow(dead_code)]
pub async fn remember(
    s: &AppState,
    source_key: &str,
    kind: &str,
    source_id: &str,
    target: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO import_ids (source_key, kind, source_id, target_id) VALUES ($1,$2,$3,$4)
         ON CONFLICT (source_key, kind, source_id) DO UPDATE SET target_id = EXCLUDED.target_id",
    )
    .bind(source_key)
    .bind(kind)
    .bind(source_id)
    .bind(target)
    .execute(&s.db)
    .await
    .map(|_| ())
}

// ---- phases --------------------------------------------------------------------------------

/// What a step of a phase reports back.
pub enum Step {
    /// More to do in this phase; continue from this cursor.
    More(Value),
    /// The phase is finished.
    Done,
}

/// The phases of an import, in order. The importers of the following changes add theirs after
/// `inventory`.
pub fn phases(job: &Job) -> &'static [&'static str] {
    let _ = job;
    &["inventory"]
}

/// Runs one step of `phase`.
async fn step(
    s: &AppState,
    job: &Job,
    client: &Client,
    phase: &str,
    cursor: &Value,
    counts: &mut Map<String, Value>,
) -> Result<Step, ImportError> {
    match phase {
        "inventory" => inventory(s, job, client, cursor, counts).await,
        _ => Ok(Step::Done),
    }
}

/// Counts what the selection holds, one project or space per step, so the progress of the
/// import can be shown against a total.
async fn inventory(
    s: &AppState,
    job: &Job,
    client: &Client,
    cursor: &Value,
    counts: &mut Map<String, Value>,
) -> Result<Step, ImportError> {
    let selection = job.options().selection;
    let i = cursor["next"].as_u64().unwrap_or(0) as usize;
    let Some(key) = selection.get(i) else {
        return Ok(Step::Done);
    };
    match atlassian::count(client, key).await {
        Ok(n) => {
            let total = counts
                .get("source_items")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            counts.insert("source_items".into(), json!(total + n));
            counts.insert("source_containers".into(), json!(i as u64 + 1));
        }
        Err(ImportError::NotFound | ImportError::Forbidden) => {
            problem(
                s,
                job.id,
                Severity::Error,
                "container",
                key,
                "not found, or the account may not read it",
            )
            .await
            .map_err(|e| ImportError::Unexpected(e.to_string()))?;
        }
        Err(e) => return Err(e),
    }
    Ok(Step::More(json!({"next": i + 1})))
}

// ---- the worker ----------------------------------------------------------------------------

/// A job whose worker has not renewed its heartbeat for this long is taken over by another.
const STALE: &str = "2 minutes";

/// Runs imports in the background, one at a time per instance.
pub async fn run(s: AppState) {
    loop {
        match claim(&s).await {
            Ok(Some(id)) => {
                if let Err(e) = process(&s, id).await {
                    tracing::warn!(job = %id, error = %e, "import step failed");
                }
            }
            Ok(None) => tokio::time::sleep(Duration::from_secs(3)).await,
            Err(e) => {
                tracing::warn!(error = %e, "import worker could not read jobs");
                tokio::time::sleep(Duration::from_secs(10)).await;
            }
        }
    }
}

/// Takes a running job nobody is working on.
pub async fn claim(s: &AppState) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "UPDATE import_jobs SET heartbeat_at = now()
          WHERE id = (SELECT id FROM import_jobs
                       WHERE status = 'running'
                         AND (heartbeat_at IS NULL OR heartbeat_at < now() - interval '{STALE}')
                       ORDER BY created_at LIMIT 1 FOR UPDATE SKIP LOCKED)
          RETURNING id"
    )))
    .fetch_optional(&s.db)
    .await
}

/// Runs a job until it is done, paused, cancelled or fails. Progress is saved after every step.
pub async fn process(s: &AppState, id: Uuid) -> Result<(), sqlx::Error> {
    let Some(job) = load(s, id).await? else {
        return Ok(());
    };
    let client = match client_for(s, &job).await {
        Ok(c) => c,
        Err(e) => return fail(s, &job, &e.to_string()).await,
    };
    let order = phases(&job);
    let mut index = order.iter().position(|p| *p == job.phase).unwrap_or(0);
    let mut cursor = job.cursor.0.clone();
    let mut counts = job.counts.0.as_object().cloned().unwrap_or_default();
    while let Some(phase) = order.get(index) {
        let outcome = step(s, &job, &client, phase, &cursor, &mut counts).await;
        let (next_phase, next_cursor) = match outcome {
            Ok(Step::More(c)) => (*phase, c),
            Ok(Step::Done) => {
                index += 1;
                (order.get(index).copied().unwrap_or(""), json!({}))
            }
            Err(e) => return fail(s, &job, &e.to_string()).await,
        };
        cursor = next_cursor;
        // Save, and see whether someone paused or cancelled it meanwhile.
        let status: Option<String> = sqlx::query_scalar(
            "UPDATE import_jobs
                SET phase = $2, cursor = $3,
                    counts = $4 || jsonb_build_object('problems', COALESCE(counts->'problems', '0'::jsonb)),
                    heartbeat_at = now(), updated_at = now()
              WHERE id = $1 RETURNING status",
        )
        .bind(id)
        .bind(next_phase)
        .bind(&cursor)
        .bind(Value::Object(counts.clone()))
        .fetch_optional(&s.db)
        .await?;
        if status.as_deref() != Some("running") {
            return Ok(()); // paused or cancelled: stop here, the cursor says where to go on
        }
    }
    finish(s, &job).await
}

async fn finish(s: &AppState, job: &Job) -> Result<(), sqlx::Error> {
    // A real run is over: the credentials go. A dry run keeps them for the real run.
    sqlx::query(
        "UPDATE import_jobs SET status = 'completed', finished_at = now(), updated_at = now(),
                heartbeat_at = NULL, secret = CASE WHEN dry_run THEN secret END
          WHERE id = $1 AND status = 'running'",
    )
    .bind(job.id)
    .execute(&s.db)
    .await
    .map(|_| ())
}

async fn fail(s: &AppState, job: &Job, error: &str) -> Result<(), sqlx::Error> {
    // The credentials stay: after fixing the cause the import can be resumed.
    sqlx::query(
        "UPDATE import_jobs SET status = 'failed', error = $2, updated_at = now(), heartbeat_at = NULL
          WHERE id = $1 AND status = 'running'",
    )
    .bind(job.id)
    .bind(truncate(error, 2000))
    .execute(&s.db)
    .await
    .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_have_sane_defaults_and_bounds() {
        assert_eq!(Options::default().check(), Ok(()));
        let partial: Options = serde_json::from_value(json!({"concurrency": 8})).unwrap();
        assert_eq!((partial.concurrency, partial.batch_size), (8, 100));
        for bad in [
            json!({"concurrency": 0}),
            json!({"requests_per_second": 1000}),
            json!({"batch_size": 5}),
            json!({"max_attachment_mb": 0}),
            json!({"selection": [""]}),
        ] {
            let o: Options = serde_json::from_value(bad.clone()).unwrap();
            assert!(o.check().is_err(), "{bad}");
        }
        assert!(serde_json::from_value::<Options>(json!({"unknown": 1})).is_err());
    }

    #[test]
    fn hints_show_only_the_end_of_a_token() {
        let token: String = "abcdefghijkl".into();
        assert_eq!(hint(&token), "…ijkl");
        assert_eq!(hint("ab"), "…ab");
    }
}
