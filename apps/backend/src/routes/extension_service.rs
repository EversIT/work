//! The account an app acts with where no person is present (`services::extensions::service_account`): what it
//! may reach, which is nothing until an administrator adds it to a project.
//!
//! Only for an app that was granted the scope `identity:service` when it was installed. The role is at most
//! `admin`, never `owner`: an app does not own a project.

use axum::{
    extract::{Path, State},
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
    security::auth::AuthUser,
    services::extensions::{manifest::Manifest, service_account},
    state::AppState,
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(get_service))
        .routes(routes!(allow_project, remove_project))
}

#[derive(Serialize, ToSchema)]
pub struct ServiceProjectOut {
    pub project_id: Uuid,
    pub name: String,
    pub role: String,
}

#[derive(Serialize, ToSchema)]
pub struct ServiceOut {
    /// The app asked for it and the administrator approved it when installing.
    pub granted: bool,
    /// The projects the app may work in, and as what.
    pub projects: Vec<ServiceProjectOut>,
}

#[derive(Deserialize, ToSchema)]
pub struct ServiceRoleBody {
    /// `viewer`, `member` or `admin`
    pub role: String,
}

/// `(ext_id, name, granted)` of an installation.
async fn installation(s: &AppState, id: Uuid) -> ApiResult<(String, String, bool)> {
    let row: Option<(String, Value, Value)> = sqlx::query_as(
        "SELECT i.ext_id, p.manifest, i.granted_scopes
           FROM extension_installations i JOIN extension_packages p ON p.id = i.package_id WHERE i.id = $1",
    )
    .bind(id)
    .fetch_optional(&s.db)
    .await?;
    let (ext, manifest, scopes) = row.ok_or(ApiError::NotFound)?;
    let name = Manifest::parse(&serde_json::to_vec(&manifest).unwrap_or_default())
        .map(|m| m.name)
        .unwrap_or_else(|_| ext.clone());
    let granted = scopes
        .as_array()
        .is_some_and(|a| a.iter().any(|g| g == "identity:service"));
    Ok((ext, name, granted))
}

/// Which projects the account of an app can work in.
#[utoipa::path(get, operation_id = "getAppService", path = "/admin/extensions/apps/{id}/service", tag = "extensions",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = ServiceOut), (status = 404)), security(("bearer" = [])))]
async fn get_service(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ServiceOut>> {
    require_admin(&s, &user).await?;
    let (_, _, granted) = installation(&s, id).await?;
    let rows: Vec<(Uuid, String, String)> = sqlx::query_as(
        "SELECT p.id, p.name, m.role FROM users u
           JOIN project_members m ON m.user_id = u.id JOIN projects p ON p.id = m.project_id
          WHERE u.service_for = $1 AND u.deleted_at IS NULL ORDER BY lower(p.name)",
    )
    .bind(id)
    .fetch_all(&s.db)
    .await?;
    Ok(Json(ServiceOut {
        granted,
        projects: rows
            .into_iter()
            .map(|(project_id, name, role)| ServiceProjectOut {
                project_id,
                name,
                role,
            })
            .collect(),
    }))
}

/// Lets the account of the app work in a project, as `viewer`, `member` or `admin`.
#[utoipa::path(put, operation_id = "allowAppServiceProject", path = "/admin/extensions/apps/{id}/service/projects/{project_id}", tag = "extensions",
    params(("id" = Uuid, Path), ("project_id" = Uuid, Path)), request_body = ServiceRoleBody,
    responses((status = 200, body = OkOut), (status = 400), (status = 404), (status = 409)), security(("bearer" = [])))]
async fn allow_project(
    State(s): State<AppState>,
    user: AuthUser,
    Path((id, project_id)): Path<(Uuid, Uuid)>,
    Json(b): Json<ServiceRoleBody>,
) -> ApiResult<Json<OkOut>> {
    require_admin(&s, &user).await?;
    user.require_session()?;
    if !matches!(b.role.as_str(), "viewer" | "member" | "admin") {
        return Err(ApiError::BadRequest(
            "invalid: the role is viewer, member or admin".into(),
        ));
    }
    let (ext, name, granted) = installation(&s, id).await?;
    if !granted {
        // The scope is what the administrator approved when installing; adding it later is not possible here.
        return Err(ApiError::Conflict);
    }
    let (exists,): (bool,) = sqlx::query_as("SELECT EXISTS (SELECT 1 FROM projects WHERE id = $1)")
        .bind(project_id)
        .fetch_one(&s.db)
        .await?;
    if !exists {
        return Err(ApiError::NotFound);
    }
    let account = service_account::ensure(&s.db, id, &name).await?;
    sqlx::query(
        "INSERT INTO project_members (project_id, user_id, role) VALUES ($1, $2, $3)
         ON CONFLICT (project_id, user_id) DO UPDATE SET role = EXCLUDED.role",
    )
    .bind(project_id)
    .bind(account)
    .bind(&b.role)
    .execute(&s.db)
    .await?;
    audit(
        &s,
        user.id,
        "extension.service_access",
        Some(ext),
        json!({"app": name, "account": account, "project": project_id, "role": b.role}),
    )
    .await?;
    Ok(Json(OkOut { ok: true }))
}

/// Takes the account of the app out of a project.
#[utoipa::path(delete, operation_id = "removeAppServiceProject", path = "/admin/extensions/apps/{id}/service/projects/{project_id}", tag = "extensions",
    params(("id" = Uuid, Path), ("project_id" = Uuid, Path)),
    responses((status = 200, body = OkOut), (status = 404)), security(("bearer" = [])))]
async fn remove_project(
    State(s): State<AppState>,
    user: AuthUser,
    Path((id, project_id)): Path<(Uuid, Uuid)>,
) -> ApiResult<Json<OkOut>> {
    require_admin(&s, &user).await?;
    user.require_session()?;
    let (ext, name, _) = installation(&s, id).await?;
    let gone = sqlx::query(
        "DELETE FROM project_members WHERE project_id = $1
            AND user_id IN (SELECT id FROM users WHERE service_for = $2)",
    )
    .bind(project_id)
    .bind(id)
    .execute(&s.db)
    .await?
    .rows_affected();
    if gone == 0 {
        return Err(ApiError::NotFound);
    }
    audit(
        &s,
        user.id,
        "extension.service_access",
        Some(ext),
        json!({"app": name, "project": project_id, "role": null}),
    )
    .await?;
    Ok(Json(OkOut { ok: true }))
}
