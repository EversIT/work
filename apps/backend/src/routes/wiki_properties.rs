//! Page properties reports, as in Confluence: pages carry key/value facts in their first two-column
//! table (usually from a template), and a report on another page lists those facts for every page
//! with a label. The report is computed when it is read, so it is always up to date, and it only
//! ever shows pages the reader may open.

use axum::{
    extract::{Path, Query, State},
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use crate::{
    domain::rich,
    error::{ApiError, ApiResult},
    security::auth::AuthUser,
    security::authz::{require_page_role, require_wiki_space_role, Role},
    state::AppState,
};

/// More rows than this make a report nobody reads; the newest pages win.
const MAX_ROWS: i64 = 100;

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(properties_report))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ReportQuery {
    /// The label whose pages are listed.
    pub label: String,
}

#[derive(Serialize, ToSchema)]
pub struct ReportRow {
    pub id: Uuid,
    pub number: i64,
    pub title: String,
    pub updated_at: DateTime<Utc>,
    /// Key/value pairs in the order of the page's table.
    pub properties: Vec<ReportCell>,
}

#[derive(Serialize, ToSchema)]
pub struct ReportCell {
    pub key: String,
    pub value: String,
}

#[derive(Serialize, ToSchema)]
pub struct PropertiesReport {
    /// Every key found, in the order first seen: the report's columns.
    pub columns: Vec<String>,
    pub rows: Vec<ReportRow>,
}

#[utoipa::path(get, operation_id = "wikiPropertiesReport", path = "/wiki/spaces/{id}/properties", tag = "wiki",
    params(("id" = Uuid, Path), ReportQuery),
    responses((status = 200, body = PropertiesReport), (status = 400), (status = 404)), security(("bearer" = [])))]
async fn properties_report(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Query(q): Query<ReportQuery>,
) -> ApiResult<Json<PropertiesReport>> {
    require_wiki_space_role(&s.db, user.id, id, Role::Viewer).await?;
    let label = q.label.trim().to_lowercase();
    if label.is_empty() || label.len() > 50 {
        return Err(ApiError::BadRequest("a label is needed".into()));
    }
    let pages: Vec<(Uuid, i64, String, DateTime<Utc>, Value)> = sqlx::query_as(
        "SELECT p.id, p.number::bigint, p.title, p.updated_at, p.body FROM pages p
          WHERE p.space_id = $1 AND p.deleted_at IS NULL
            AND EXISTS (SELECT 1 FROM page_labels l WHERE l.page_id = p.id AND l.label = $2)
          ORDER BY p.updated_at DESC
          LIMIT $3",
    )
    .bind(id)
    .bind(&label)
    .bind(MAX_ROWS)
    .fetch_all(&s.db)
    .await?;
    let mut columns: Vec<String> = Vec::new();
    let mut rows = Vec::with_capacity(pages.len());
    for (pid, number, title, updated_at, body) in pages {
        // Restricted pages (or pages below one) stay out for whoever may not open them.
        if require_page_role(&s.db, user.id, pid, Role::Viewer)
            .await
            .is_err()
        {
            continue;
        }
        let properties: Vec<ReportCell> = rich::page_properties(&body)
            .into_iter()
            .map(|(key, value)| ReportCell { key, value })
            .collect();
        for c in &properties {
            if !columns.contains(&c.key) && columns.len() < 30 {
                columns.push(c.key.clone());
            }
        }
        rows.push(ReportRow {
            id: pid,
            number,
            title,
            updated_at,
            properties,
        });
    }
    rows.sort_by_key(|r| r.title.to_lowercase());
    Ok(Json(PropertiesReport { columns, rows }))
}
