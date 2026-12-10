//! Imports from Jira and Confluence, for instance administrators.
//!
//! The flow: create an import with the site and credentials (they are encrypted at once and
//! never shown again, only their last characters), test the sign-in, list the projects or spaces
//! and choose, optionally run it dry (reads and reports, writes nothing), then start it. It runs
//! in the background (`services::import`); it can be paused, resumed after a failure, or
//! cancelled. Every step lands in the admin audit log.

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
    services::import::{
        self,
        atlassian::{self, Account, Container, ImportError},
        Options, Secret,
    },
    state::AppState,
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_imports, create_import))
        .routes(routes!(get_import, update_import, delete_import))
        .routes(routes!(test_import))
        .routes(routes!(list_containers))
        .routes(routes!(start_import))
        .routes(routes!(pause_import))
        .routes(routes!(resume_import))
        .routes(routes!(cancel_import))
        .routes(routes!(list_problems))
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct ImportOut {
    pub id: Uuid,
    /// `jira` or `confluence`.
    pub source: String,
    /// `cloud` or `datacenter`.
    pub flavor: String,
    pub site: String,
    /// `basic` (e-mail and API token) or `bearer` (personal access token).
    pub auth_kind: String,
    /// The end of the stored token, or empty once the credentials were deleted.
    pub credential_hint: String,
    pub has_credentials: bool,
    pub target_project_id: Uuid,
    /// `draft`, `running`, `paused`, `completed`, `failed` or `cancelled`.
    pub status: String,
    pub dry_run: bool,
    pub phase: String,
    #[schema(value_type = Object)]
    pub counts: sqlx::types::Json<Value>,
    #[schema(value_type = Object)]
    pub options: sqlx::types::Json<Value>,
    pub error: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
}

const COLS: &str = "id, source, flavor, base_url AS site, auth_kind,
    CASE WHEN secret IS NULL THEN '' ELSE secret_hint END AS credential_hint,
    secret IS NOT NULL AS has_credentials, target_project_id, status, dry_run, phase, counts,
    options, error, created_at, updated_at, started_at, finished_at";

async fn get_out(s: &AppState, id: Uuid) -> ApiResult<ImportOut> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLS} FROM import_jobs WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&s.db)
    .await?
    .ok_or(ApiError::NotFound)
}

fn import_error(e: ImportError) -> ApiError {
    // The person sees what went wrong at the source, in plain words; nothing internal.
    ApiError::BadRequest(e.to_string())
}

#[utoipa::path(get, operation_id = "listImports", path = "/admin/imports", tag = "admin",
    responses((status = 200, body = Vec<ImportOut>), (status = 404)), security(("bearer" = [])))]
async fn list_imports(
    State(s): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<Vec<ImportOut>>> {
    require_admin(&s, &user).await?;
    let rows = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLS} FROM import_jobs ORDER BY created_at DESC LIMIT 200"
    )))
    .fetch_all(&s.db)
    .await?;
    Ok(Json(rows))
}

#[derive(Deserialize, ToSchema)]
pub struct ImportBody {
    /// `jira` or `confluence`.
    pub source: String,
    /// The site: `https://<name>.atlassian.net` for Cloud, the Data Center address otherwise.
    pub site: String,
    /// Atlassian Cloud: the account's e-mail address (with an API token). Leave out for a Data
    /// Center personal access token.
    pub email: Option<String>,
    pub token: String,
    /// The project the imported workspaces and wiki spaces go to.
    pub target_project_id: Uuid,
    pub options: Option<Options>,
}

#[utoipa::path(post, operation_id = "createImport", path = "/admin/imports", tag = "admin",
    request_body = ImportBody,
    responses((status = 200, body = ImportOut), (status = 400), (status = 404), (status = 503)), security(("bearer" = [])))]
async fn create_import(
    State(s): State<AppState>,
    user: AuthUser,
    Json(b): Json<ImportBody>,
) -> ApiResult<Json<ImportOut>> {
    require_admin(&s, &user).await?;
    if !matches!(b.source.as_str(), "jira" | "confluence") {
        return Err(ApiError::BadRequest(
            "source must be jira or confluence".into(),
        ));
    }
    let (site, flavor) = atlassian::normalise_site(&b.site).map_err(import_error)?;
    let token = b.token.trim();
    if token.is_empty() || token.len() > 4_000 {
        return Err(ApiError::BadRequest("token is missing or too long".into()));
    }
    let email = b
        .email
        .as_deref()
        .map(str::trim)
        .filter(|e| !e.is_empty())
        .map(str::to_owned);
    if email
        .as_ref()
        .is_some_and(|e| e.len() > 320 || !e.contains('@'))
    {
        return Err(ApiError::BadRequest(
            "email is not an e-mail address".into(),
        ));
    }
    if flavor == atlassian::Flavor::Cloud && email.is_none() {
        return Err(ApiError::BadRequest(
            "Atlassian Cloud needs the account's e-mail address with the API token".into(),
        ));
    }
    let options = b.options.unwrap_or_default();
    options.check().map_err(ApiError::BadRequest)?;
    let exists: Option<(Uuid,)> = sqlx::query_as("SELECT id FROM projects WHERE id = $1")
        .bind(b.target_project_id)
        .fetch_optional(&s.db)
        .await?;
    exists.ok_or_else(|| ApiError::BadRequest("target_project_id is not a project".into()))?;

    let id = Uuid::new_v4();
    let auth_kind = if email.is_some() { "basic" } else { "bearer" };
    let sealed = import::seal(
        &s,
        id,
        &Secret {
            email,
            token: token.to_owned(),
        },
    )?;
    sqlx::query(
        "INSERT INTO import_jobs (id, source, flavor, base_url, source_key, auth_kind, secret, secret_hint,
                                  target_project_id, options, created_by)
         VALUES ($1,$2,$3,$4,$4,$5,$6,$7,$8,$9,$10)",
    )
    .bind(id)
    .bind(&b.source)
    .bind(flavor.as_str())
    .bind(&site)
    .bind(auth_kind)
    .bind(&sealed)
    .bind(import::hint(token))
    .bind(b.target_project_id)
    .bind(serde_json::to_value(&options).map_err(|e| ApiError::Internal(Box::new(e)))?)
    .bind(user.id)
    .execute(&s.db)
    .await?;
    audit(
        &s,
        user.id,
        "import.create",
        Some(id.to_string()),
        json!({"source": b.source, "site": site, "flavor": flavor.as_str()}),
    )
    .await?;
    Ok(Json(get_out(&s, id).await?))
}

#[utoipa::path(get, operation_id = "getImport", path = "/admin/imports/{id}", tag = "admin",
    params(("id" = Uuid, Path)), responses((status = 200, body = ImportOut), (status = 404)), security(("bearer" = [])))]
async fn get_import(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ImportOut>> {
    require_admin(&s, &user).await?;
    Ok(Json(get_out(&s, id).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct ImportPatch {
    pub options: Option<Options>,
    /// New credentials (for example after the old token expired). Both or the token alone.
    pub email: Option<String>,
    pub token: Option<String>,
}

/// Changes options or credentials of an import that is not running.
#[utoipa::path(patch, operation_id = "updateImport", path = "/admin/imports/{id}", tag = "admin",
    params(("id" = Uuid, Path)), request_body = ImportPatch,
    responses((status = 200, body = ImportOut), (status = 400), (status = 404), (status = 409)), security(("bearer" = [])))]
async fn update_import(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<ImportPatch>,
) -> ApiResult<Json<ImportOut>> {
    require_admin(&s, &user).await?;
    let job = import::load(&s, id).await?.ok_or(ApiError::NotFound)?;
    if job.status == "running" {
        return Err(ApiError::Conflict);
    }
    if let Some(o) = &b.options {
        o.check().map_err(ApiError::BadRequest)?;
        sqlx::query("UPDATE import_jobs SET options = $2, updated_at = now() WHERE id = $1")
            .bind(id)
            .bind(serde_json::to_value(o).map_err(|e| ApiError::Internal(Box::new(e)))?)
            .execute(&s.db)
            .await?;
    }
    if let Some(token) = b.token.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        let old = job.secret.as_deref().and_then(|x| import::open(&s, id, x));
        let email = b
            .email
            .map(|e| e.trim().to_owned())
            .filter(|e| !e.is_empty())
            .or(old.and_then(|o| o.email));
        if job.auth_kind == "basic" && email.is_none() {
            return Err(ApiError::BadRequest("email is required".into()));
        }
        let sealed = import::seal(
            &s,
            id,
            &Secret {
                email,
                token: token.to_owned(),
            },
        )?;
        sqlx::query("UPDATE import_jobs SET secret = $2, secret_hint = $3, updated_at = now() WHERE id = $1")
            .bind(id)
            .bind(&sealed)
            .bind(import::hint(token))
            .execute(&s.db)
            .await?;
        audit(
            &s,
            user.id,
            "import.credentials",
            Some(id.to_string()),
            json!({}),
        )
        .await?;
    }
    Ok(Json(get_out(&s, id).await?))
}

/// Deletes an import that is not running, with its report. What it imported stays, and so does
/// the record of what it imported, so a later import of the same source updates instead of
/// duplicating.
#[utoipa::path(delete, operation_id = "deleteImport", path = "/admin/imports/{id}", tag = "admin",
    params(("id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 404), (status = 409)), security(("bearer" = [])))]
async fn delete_import(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    require_admin(&s, &user).await?;
    let gone = sqlx::query("DELETE FROM import_jobs WHERE id = $1 AND status <> 'running'")
        .bind(id)
        .execute(&s.db)
        .await?
        .rows_affected();
    if gone == 0 {
        return Err(if import::load(&s, id).await?.is_some() {
            ApiError::Conflict
        } else {
            ApiError::NotFound
        });
    }
    audit(
        &s,
        user.id,
        "import.delete",
        Some(id.to_string()),
        json!({}),
    )
    .await?;
    Ok(Json(OkOut { ok: true }))
}

/// Signs in to the source with the stored credentials and says as whom.
#[utoipa::path(post, operation_id = "testImport", path = "/admin/imports/{id}/test", tag = "admin",
    params(("id" = Uuid, Path)), responses((status = 200, body = Account), (status = 400), (status = 404)), security(("bearer" = [])))]
async fn test_import(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Account>> {
    require_admin(&s, &user).await?;
    let job = import::load(&s, id).await?.ok_or(ApiError::NotFound)?;
    let client = import::client_for(&s, &job).await.map_err(import_error)?;
    Ok(Json(
        atlassian::myself(&client).await.map_err(import_error)?,
    ))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ContainersQuery {
    /// Also count the issues or pages of the first 100 (slower).
    #[serde(default)]
    pub counts: bool,
}

/// The Jira projects or Confluence spaces the account can read, to choose from.
#[utoipa::path(get, operation_id = "listImportSources", path = "/admin/imports/{id}/sources", tag = "admin",
    params(("id" = Uuid, Path), ContainersQuery),
    responses((status = 200, body = Vec<Container>), (status = 400), (status = 404)), security(("bearer" = [])))]
async fn list_containers(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Query(q): Query<ContainersQuery>,
) -> ApiResult<Json<Vec<Container>>> {
    require_admin(&s, &user).await?;
    let job = import::load(&s, id).await?.ok_or(ApiError::NotFound)?;
    let client = import::client_for(&s, &job).await.map_err(import_error)?;
    let mut list = atlassian::containers(&client).await.map_err(import_error)?;
    if q.counts {
        for c in list.iter_mut().take(100) {
            c.count = atlassian::count(&client, &c.key).await.ok();
        }
    }
    Ok(Json(list))
}

#[derive(Deserialize, ToSchema)]
pub struct StartImportBody {
    /// Read and report only; nothing is written.
    #[serde(default)]
    pub dry_run: bool,
}

/// Starts the import from the beginning. An earlier run of it is replaced (its report too);
/// what was already imported is updated, not duplicated.
#[utoipa::path(post, operation_id = "startImport", path = "/admin/imports/{id}/start", tag = "admin",
    params(("id" = Uuid, Path)), request_body = StartImportBody,
    responses((status = 200, body = ImportOut), (status = 400), (status = 404), (status = 409)), security(("bearer" = [])))]
async fn start_import(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<StartImportBody>,
) -> ApiResult<Json<ImportOut>> {
    require_admin(&s, &user).await?;
    let job = import::load(&s, id).await?.ok_or(ApiError::NotFound)?;
    if job.status == "running" {
        return Err(ApiError::Conflict);
    }
    if job.secret.is_none() {
        return Err(ApiError::BadRequest(
            "the credentials were deleted when the import ended: enter them again".into(),
        ));
    }
    if job.options().selection.is_empty() {
        return Err(ApiError::BadRequest(
            "choose the projects or spaces to import first".into(),
        ));
    }
    let mut tx = s.db.begin().await?;
    sqlx::query("DELETE FROM import_problems WHERE job_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE import_jobs SET status = 'running', dry_run = $2, phase = '', cursor = '{}', counts = '{}',
                error = NULL, started_at = now(), finished_at = NULL, heartbeat_at = NULL, updated_at = now()
          WHERE id = $1",
    )
    .bind(id)
    .bind(b.dry_run)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    audit(
        &s,
        user.id,
        "import.start",
        Some(id.to_string()),
        json!({"dry_run": b.dry_run}),
    )
    .await?;
    Ok(Json(get_out(&s, id).await?))
}

/// Moves an import from one status to another, if it is in one of `from`.
async fn transition(
    s: &AppState,
    user: &AuthUser,
    id: Uuid,
    from: &[&str],
    to: &str,
    action: &str,
) -> ApiResult<Json<ImportOut>> {
    require_admin(s, user).await?;
    let mut sql = String::from(
        "UPDATE import_jobs SET status = $2, updated_at = now(), heartbeat_at = NULL, error = NULL",
    );
    if to == "cancelled" {
        // An import that will not continue does not keep the credentials.
        sql.push_str(", secret = NULL, finished_at = now()");
    }
    sql.push_str(" WHERE id = $1 AND status = ANY($3)");
    let changed = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(to)
        .bind(from)
        .execute(&s.db)
        .await?
        .rows_affected();
    if changed == 0 {
        return Err(if import::load(s, id).await?.is_some() {
            ApiError::Conflict
        } else {
            ApiError::NotFound
        });
    }
    audit(s, user.id, action, Some(id.to_string()), json!({})).await?;
    Ok(Json(get_out(s, id).await?))
}

/// Pauses a running import after its current step.
#[utoipa::path(post, operation_id = "pauseImport", path = "/admin/imports/{id}/pause", tag = "admin",
    params(("id" = Uuid, Path)), responses((status = 200, body = ImportOut), (status = 404), (status = 409)), security(("bearer" = [])))]
async fn pause_import(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ImportOut>> {
    transition(&s, &user, id, &["running"], "paused", "import.pause").await
}

/// Continues a paused or failed import where it stopped.
#[utoipa::path(post, operation_id = "resumeImport", path = "/admin/imports/{id}/resume", tag = "admin",
    params(("id" = Uuid, Path)), responses((status = 200, body = ImportOut), (status = 404), (status = 409)), security(("bearer" = [])))]
async fn resume_import(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ImportOut>> {
    transition(
        &s,
        &user,
        id,
        &["paused", "failed"],
        "running",
        "import.resume",
    )
    .await
}

/// Stops an import for good and deletes its credentials. What it imported so far stays.
#[utoipa::path(post, operation_id = "cancelImport", path = "/admin/imports/{id}/cancel", tag = "admin",
    params(("id" = Uuid, Path)), responses((status = 200, body = ImportOut), (status = 404), (status = 409)), security(("bearer" = [])))]
async fn cancel_import(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ImportOut>> {
    transition(
        &s,
        &user,
        id,
        &["draft", "running", "paused", "failed"],
        "cancelled",
        "import.cancel",
    )
    .await
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct ProblemOut {
    pub id: i64,
    pub at: DateTime<Utc>,
    /// `info`, `warning` or `error`.
    pub severity: String,
    pub kind: String,
    pub source_id: String,
    pub message: String,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ProblemsQuery {
    /// Continue after this problem id.
    pub after: Option<i64>,
    /// At most this many (1-1000, default 200).
    pub limit: Option<i64>,
}

/// The report of an import: everything that was not taken over exactly, oldest first.
#[utoipa::path(get, operation_id = "listImportProblems", path = "/admin/imports/{id}/problems", tag = "admin",
    params(("id" = Uuid, Path), ProblemsQuery),
    responses((status = 200, body = Vec<ProblemOut>), (status = 404)), security(("bearer" = [])))]
async fn list_problems(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Query(q): Query<ProblemsQuery>,
) -> ApiResult<Json<Vec<ProblemOut>>> {
    require_admin(&s, &user).await?;
    import::load(&s, id).await?.ok_or(ApiError::NotFound)?;
    let rows = sqlx::query_as(
        "SELECT id, at, severity, kind, source_id, message FROM import_problems
          WHERE job_id = $1 AND id > $2 ORDER BY id LIMIT $3",
    )
    .bind(id)
    .bind(q.after.unwrap_or(0))
    .bind(q.limit.unwrap_or(200).clamp(1, 1000))
    .fetch_all(&s.db)
    .await?;
    Ok(Json(rows))
}
