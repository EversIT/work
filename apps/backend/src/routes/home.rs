//! Home: what happened lately in every app the caller is part of, as one feed.
//!
//! Candidates are gathered in SQL from the workspaces the caller is a member of; each is then
//! checked with the same rules as opening it (`require_card_role`, `require_page_role`), so the
//! feed never shows an issue in a private project or a page behind a restriction. Repeated
//! changes by one person to one thing within an hour fold into one entry.

use std::collections::HashMap;

use axum::{
    extract::{Query, State},
    Json,
};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use crate::{
    error::{ApiError, ApiResult},
    security::auth::AuthUser,
    security::authz::{require_card_role, require_page_role, Role},
    state::AppState,
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(activity))
}

/// Candidates read per request; the readable ones among them make the page.
const CANDIDATES: i64 = 150;
const FOLD: Duration = Duration::hours(1);

#[derive(Serialize, ToSchema, sqlx::FromRow, Clone)]
pub struct HomeActivity {
    /// `issue_created`, `issue_updated`, `issue_comment`, `page_created`, `page_edited`,
    /// `page_comment`.
    pub kind: String,
    pub at: DateTime<Utc>,
    pub actor_id: Option<Uuid>,
    pub actor_name: Option<String>,
    pub workspace_id: Uuid,
    pub workspace_key: String,
    pub workspace_name: String,
    /// What it is about: the issue's summary or the page's title.
    pub title: String,
    pub card_id: Option<Uuid>,
    /// `ACME-12`
    pub issue_key: Option<String>,
    pub page_id: Option<Uuid>,
    /// The page's number in its space, for its address.
    pub page_number: Option<i32>,
    pub space_key: Option<String>,
    pub space_name: Option<String>,
    /// How many changes were folded into this entry.
    #[sqlx(default)]
    pub count: i32,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ActivityQuery {
    /// Only entries before this moment (the `at` of the last entry seen).
    pub before: Option<DateTime<Utc>>,
    /// 1-50, default 30.
    pub limit: Option<i64>,
    /// Only one app's entries: `wiki` (pages) or `issues`; all of them without it.
    pub app: Option<String>,
    /// Only pages of this wiki space (issues are left out).
    pub space_id: Option<Uuid>,
    /// Only entries of this project.
    pub workspace_id: Option<Uuid>,
}

/// The feed of Home: newest first, across projects and the wiki.
#[utoipa::path(get, operation_id = "homeActivity", path = "/home/activity", tag = "home",
    params(ActivityQuery), responses((status = 200, body = Vec<HomeActivity>), (status = 400)),
    security(("bearer" = [])))]
async fn activity(
    State(s): State<AppState>,
    user: AuthUser,
    Query(q): Query<ActivityQuery>,
) -> ApiResult<Json<Vec<HomeActivity>>> {
    let limit = q.limit.unwrap_or(30);
    if !(1..=50).contains(&limit) {
        return Err(ApiError::BadRequest("limit must be 1-50".into()));
    }
    // The kinds are `issue_…` and `page_…`: the app picks by that prefix.
    let kind_like = match q.app.as_deref() {
        None => None,
        Some("wiki") => Some("page\\_%"),
        Some("issues") => Some("issue\\_%"),
        Some(_) => return Err(ApiError::BadRequest("app must be wiki or issues".into())),
    };
    let before = q.before.unwrap_or_else(Utc::now);
    let rows: Vec<HomeActivity> = sqlx::query_as(
        "WITH mine AS (
             SELECT w.id, w.key_prefix, w.name FROM workspaces w
               JOIN project_members m ON m.project_id = w.project_id AND m.user_id = $1
         ),
         feed AS (
             SELECT 'issue_created' AS kind, c.created_at AS at, c.created_by AS actor_id,
                    c.workspace_id, c.id AS card_id, NULL::uuid AS page_id
               FROM cards c JOIN mine ON mine.id = c.workspace_id
              WHERE c.deleted_at IS NULL AND c.created_at < $2 AND c.created_by_type = 'user'
             UNION ALL
             SELECT CASE a.type WHEN 'comment' THEN 'issue_comment' ELSE 'issue_updated' END,
                    a.created_at, a.created_by, c.workspace_id, c.id, NULL
               FROM card_activities a JOIN cards c ON c.id = a.card_id AND c.deleted_at IS NULL
               JOIN mine ON mine.id = c.workspace_id
              WHERE a.type IN ('comment','update') AND a.created_at < $2 AND a.created_by_type = 'user'
             UNION ALL
             SELECT CASE WHEN v.version = 1 THEN 'page_created' ELSE 'page_edited' END,
                    v.created_at, v.author_id, ws.workspace_id, NULL, v.page_id
               FROM page_versions v JOIN pages p ON p.id = v.page_id AND p.deleted_at IS NULL
               JOIN wiki_spaces ws ON ws.id = p.space_id AND ws.deleted_at IS NULL
               JOIN mine ON mine.id = ws.workspace_id
              WHERE v.created_at < $2 AND p.kind <> 'folder'
             UNION ALL
             SELECT 'page_comment', pc.created_at, pc.author_id, ws.workspace_id, NULL, pc.page_id
               FROM page_comments pc JOIN pages p ON p.id = pc.page_id AND p.deleted_at IS NULL
               JOIN wiki_spaces ws ON ws.id = p.space_id AND ws.deleted_at IS NULL
               JOIN mine ON mine.id = ws.workspace_id
              WHERE pc.deleted_at IS NULL AND pc.created_at < $2
         )
         SELECT f.kind, f.at, f.actor_id,
                NULLIF(trim(u.first_name || ' ' || u.last_name), '') AS actor_name,
                f.workspace_id, mine.key_prefix AS workspace_key, mine.name AS workspace_name,
                COALESCE(p.title,
                         (SELECT c.data ->> tf.slug FROM cards c JOIN fields tf
                             ON (tf.card_type_id = c.card_type_id OR tf.card_type_id IS NULL)
                            AND tf.is_title AND tf.deleted_at IS NULL
                           WHERE c.id = f.card_id LIMIT 1),
                         '') AS title,
                f.card_id,
                (SELECT mine.key_prefix || '-' || c.number FROM cards c WHERE c.id = f.card_id) AS issue_key,
                f.page_id, p.number AS page_number, ws.key AS space_key, ws.name AS space_name
           FROM feed f
           JOIN mine ON mine.id = f.workspace_id
           LEFT JOIN users u ON u.id = f.actor_id
           LEFT JOIN pages p ON p.id = f.page_id
           LEFT JOIN wiki_spaces ws ON ws.id = p.space_id
         WHERE ($4::text IS NULL OR f.kind LIKE $4)
           AND ($5::uuid IS NULL OR ws.id = $5)
           AND ($6::uuid IS NULL OR f.workspace_id = $6)
          ORDER BY f.at DESC
          LIMIT $3",
    )
    .bind(user.id)
    .bind(before)
    .bind(CANDIDATES)
    .bind(kind_like)
    .bind(q.space_id)
    .bind(q.workspace_id)
    .fetch_all(&s.db)
    .await?;

    // Every card and page is checked once, however often it appears.
    let mut readable: HashMap<Uuid, bool> = HashMap::new();
    let mut out: Vec<HomeActivity> = Vec::new();
    for mut row in rows {
        let target = row.card_id.or(row.page_id).unwrap_or_default();
        let ok = match readable.get(&target) {
            Some(ok) => *ok,
            None => {
                let ok = match (row.card_id, row.page_id) {
                    (Some(c), _) => require_card_role(&s.db, user.id, c, Role::Viewer)
                        .await
                        .is_ok(),
                    (None, Some(p)) => require_page_role(&s.db, user.id, p, Role::Viewer)
                        .await
                        .is_ok(),
                    _ => false,
                };
                readable.insert(target, ok);
                ok
            }
        };
        if !ok {
            continue;
        }
        row.count = 1;
        if let Some(last) = out.last_mut() {
            if folds(last, &row) {
                last.count += 1;
                continue;
            }
        }
        if out.len() as i64 == limit {
            break;
        }
        out.push(row);
    }
    Ok(Json(out))
}

/// The same person changing the same thing again shortly before: one entry. Edits fold into a
/// creation, and comments only into comments.
fn folds(newer: &HomeActivity, older: &HomeActivity) -> bool {
    let same_target = newer.card_id == older.card_id && newer.page_id == older.page_id;
    let kinds = newer.kind == older.kind
        || (newer.kind == "page_edited" && older.kind == "page_created")
        || (newer.kind == "issue_updated" && older.kind == "issue_created");
    same_target
        && newer.actor_id == older.actor_id
        && kinds
        && newer.kind != "issue_comment"
        && newer.kind != "page_comment"
        && newer.at - older.at <= FOLD
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(kind: &str, minutes_ago: i64, page: Uuid, actor: Uuid) -> HomeActivity {
        HomeActivity {
            kind: kind.into(),
            at: Utc::now() - Duration::minutes(minutes_ago),
            actor_id: Some(actor),
            actor_name: None,
            workspace_id: Uuid::nil(),
            workspace_key: "ACME".into(),
            workspace_name: "Acme".into(),
            title: "Page".into(),
            card_id: None,
            issue_key: None,
            page_id: Some(page),
            page_number: Some(1),
            space_key: None,
            space_name: None,
            count: 1,
        }
    }

    #[test]
    fn edits_by_one_person_fold_but_comments_do_not() {
        let (page, eve, bob) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        assert!(folds(
            &entry("page_edited", 1, page, eve),
            &entry("page_edited", 20, page, eve)
        ));
        assert!(folds(
            &entry("page_edited", 1, page, eve),
            &entry("page_created", 30, page, eve)
        ));
        assert!(!folds(
            &entry("page_edited", 1, page, eve),
            &entry("page_edited", 20, page, bob)
        ));
        assert!(!folds(
            &entry("page_edited", 1, page, eve),
            &entry("page_edited", 120, page, eve)
        ));
        assert!(!folds(
            &entry("page_comment", 1, page, eve),
            &entry("page_comment", 2, page, eve)
        ));
        assert!(!folds(
            &entry("page_edited", 1, page, eve),
            &entry("page_edited", 2, Uuid::new_v4(), eve)
        ));
    }
}
