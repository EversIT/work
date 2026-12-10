//! The running version and, for administrators, whether a newer release exists.

use axum::{extract::State, Json};
use serde::Serialize;
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    error::ApiResult,
    security::auth::AuthUser,
    services::version::{self, Release},
    state::AppState,
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(get_version))
}

#[derive(Serialize, ToSchema)]
pub struct AppVersionOut {
    /// The backend's version (`0.2.0`; `dev` for builds that are not releases).
    pub version: String,
    /// Administrators only: the newest release, when it is newer than the running one.
    pub update: Option<Release>,
    /// Administrators only: whether the server looks for new releases at all.
    pub update_check: Option<bool>,
}

#[utoipa::path(get, operation_id = "getVersion", path = "/version", tag = "admin",
    responses((status = 200, body = AppVersionOut), (status = 401)), security(("bearer" = [])))]
async fn get_version(State(s): State<AppState>, user: AuthUser) -> ApiResult<Json<AppVersionOut>> {
    let admin = super::admin::require_admin(&s, &user).await.is_ok();
    let update = version::latest().filter(|r| version::is_newer(&r.version, &s.config.version));
    Ok(Json(AppVersionOut {
        version: s.config.version.clone(),
        update: if admin { update } else { None },
        update_check: admin.then_some(s.config.update_check),
    }))
}
