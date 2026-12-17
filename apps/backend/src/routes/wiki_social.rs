//! Reactions and stars of wiki pages.
//!
//! * A reaction is one emoji of a short list, once per person and page. Whoever may read a page may
//!   react to it; the list shows how many reacted and (for a tooltip) the first few names.
//! * Presence: a page open in a browser reports itself every few seconds, and answers with the
//!   others who have it open (reading or editing). Whoever is silent for a while is gone.
//! * A star marks a page for oneself. Starred pages are listed per project, and only those the
//!   reader may still open.

use axum::{
    extract::{Path, State},
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use crate::{
    error::{ApiError, ApiResult},
    security::auth::AuthUser,
    security::authz::{require_page_role, require_wiki_space_role, require_workspace_role, Role},
    state::AppState,
};

/// What a reaction can be: a short list keeps the page readable and the stored value harmless.
pub const REACTIONS: [&str; 10] = ["👍", "👏", "❤️", "🎉", "😄", "😮", "🙏", "🚀", "👀", "✅"];
/// Most names listed for one reaction.
const NAMES: i64 = 10;
/// Most starred pages listed.
const MAX_STARRED: i64 = 200;

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(get_reactions, put_reaction))
        .routes(routes!(get_star, put_star))
        .routes(routes!(list_starred))
        .routes(routes!(put_viewing, leave_viewing))
        .routes(routes!(folder_viewing))
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct ReactionCount {
    pub emoji: String,
    pub count: i64,
    /// The caller reacted with it.
    pub mine: bool,
    /// The first people who did.
    pub names: Vec<String>,
}

async fn reactions_of(s: &AppState, page: Uuid, me: Uuid) -> ApiResult<Vec<ReactionCount>> {
    let rows: Vec<ReactionCount> = sqlx::query_as(
        "SELECT r.emoji, count(*) AS count, bool_or(r.user_id = $2) AS mine,
                COALESCE((array_agg(NULLIF(trim(u.first_name || ' ' || u.last_name), '')
                                    ORDER BY r.created_at))[1:$3::int]
                         , ARRAY[]::text[]) AS names
           FROM page_reactions r JOIN users u ON u.id = r.user_id
          WHERE r.page_id = $1
          GROUP BY r.emoji
          ORDER BY min(r.created_at)",
    )
    .bind(page)
    .bind(me)
    .bind(NAMES)
    .fetch_all(&s.db)
    .await?;
    Ok(rows)
}

#[utoipa::path(get, operation_id = "getWikiPageReactions", path = "/pages/{id}/reactions", tag = "wiki",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<ReactionCount>), (status = 404)), security(("bearer" = [])))]
async fn get_reactions(
    State(s): State<AppState>,
    user: AuthUser,
    Path(page): Path<Uuid>,
) -> ApiResult<Json<Vec<ReactionCount>>> {
    require_page_role(&s.db, user.id, page, Role::Viewer).await?;
    reactions_of(&s, page, user.id).await.map(Json)
}

#[derive(Deserialize, ToSchema)]
pub struct ReactionBody {
    /// One of the offered emojis.
    pub emoji: String,
    /// `true` adds the caller's reaction, `false` takes it back.
    pub on: bool,
}

/// Adds or takes back the caller's reaction, and answers with the page's reactions.
#[utoipa::path(put, operation_id = "putWikiPageReaction", path = "/pages/{id}/reactions", tag = "wiki",
    params(("id" = Uuid, Path)), request_body = ReactionBody,
    responses((status = 200, body = Vec<ReactionCount>), (status = 400), (status = 404)), security(("bearer" = [])))]
async fn put_reaction(
    State(s): State<AppState>,
    user: AuthUser,
    Path(page): Path<Uuid>,
    Json(b): Json<ReactionBody>,
) -> ApiResult<Json<Vec<ReactionCount>>> {
    require_page_role(&s.db, user.id, page, Role::Viewer).await?;
    if !REACTIONS.contains(&b.emoji.as_str()) {
        return Err(ApiError::BadRequest(
            "emoji is not one of the offered".into(),
        ));
    }
    if b.on {
        sqlx::query(
            "INSERT INTO page_reactions (page_id, user_id, emoji) VALUES ($1, $2, $3)
             ON CONFLICT DO NOTHING",
        )
        .bind(page)
        .bind(user.id)
        .bind(&b.emoji)
        .execute(&s.db)
        .await?;
    } else {
        sqlx::query(
            "DELETE FROM page_reactions WHERE page_id = $1 AND user_id = $2 AND emoji = $3",
        )
        .bind(page)
        .bind(user.id)
        .bind(&b.emoji)
        .execute(&s.db)
        .await?;
    }
    reactions_of(&s, page, user.id).await.map(Json)
}

#[derive(Serialize, Deserialize, ToSchema)]
pub struct Star {
    pub starred: bool,
}

#[utoipa::path(get, operation_id = "getWikiPageStar", path = "/pages/{id}/star", tag = "wiki",
    params(("id" = Uuid, Path)), responses((status = 200, body = Star), (status = 404)), security(("bearer" = [])))]
async fn get_star(
    State(s): State<AppState>,
    user: AuthUser,
    Path(page): Path<Uuid>,
) -> ApiResult<Json<Star>> {
    require_page_role(&s.db, user.id, page, Role::Viewer).await?;
    let starred: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM page_stars WHERE page_id = $1 AND user_id = $2)",
    )
    .bind(page)
    .bind(user.id)
    .fetch_one(&s.db)
    .await?;
    Ok(Json(Star { starred }))
}

/// Stars or unstars the page for the caller.
#[utoipa::path(put, operation_id = "putWikiPageStar", path = "/pages/{id}/star", tag = "wiki",
    params(("id" = Uuid, Path)), request_body = Star,
    responses((status = 200, body = Star), (status = 404)), security(("bearer" = [])))]
async fn put_star(
    State(s): State<AppState>,
    user: AuthUser,
    Path(page): Path<Uuid>,
    Json(b): Json<Star>,
) -> ApiResult<Json<Star>> {
    require_page_role(&s.db, user.id, page, Role::Viewer).await?;
    if b.starred {
        sqlx::query(
            "INSERT INTO page_stars (page_id, user_id) VALUES ($1, $2) ON CONFLICT DO NOTHING",
        )
        .bind(page)
        .bind(user.id)
        .execute(&s.db)
        .await?;
    } else {
        sqlx::query("DELETE FROM page_stars WHERE page_id = $1 AND user_id = $2")
            .bind(page)
            .bind(user.id)
            .execute(&s.db)
            .await?;
    }
    Ok(Json(b))
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct StarredPage {
    pub id: Uuid,
    pub number: i32,
    pub title: String,
    pub kind: String,
    pub space_id: Uuid,
    pub space_key: String,
    pub space_name: String,
    pub starred_at: DateTime<Utc>,
}

/// The caller's starred pages of this project's wiki, the newest star first.
#[utoipa::path(get, operation_id = "listStarredWikiPages", path = "/workspaces/{id}/wiki/starred", tag = "wiki",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<StarredPage>), (status = 404)), security(("bearer" = [])))]
async fn list_starred(
    State(s): State<AppState>,
    user: AuthUser,
    Path(wid): Path<Uuid>,
) -> ApiResult<Json<Vec<StarredPage>>> {
    require_workspace_role(&s.db, user.id, wid, Role::Viewer).await?;
    let rows: Vec<StarredPage> = sqlx::query_as(
        "SELECT p.id, p.number, p.title, p.kind, p.space_id, ws.key AS space_key,
                ws.name AS space_name, st.created_at AS starred_at
           FROM page_stars st JOIN pages p ON p.id = st.page_id AND p.deleted_at IS NULL
           JOIN wiki_spaces ws ON ws.id = p.space_id AND ws.deleted_at IS NULL
          WHERE st.user_id = $1 AND ws.workspace_id = $2
          ORDER BY st.created_at DESC
          LIMIT $3",
    )
    .bind(user.id)
    .bind(wid)
    .bind(MAX_STARRED)
    .fetch_all(&s.db)
    .await?;
    // A page that became restricted (or whose space was closed) after it was starred stays out.
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        if require_page_role(&s.db, user.id, r.id, Role::Viewer)
            .await
            .is_ok()
        {
            out.push(r);
        }
    }
    Ok(Json(out))
}

/// How long someone counts as present after the last report.
const PRESENT_SECS: i64 = 40;

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Viewer {
    pub user_id: Uuid,
    pub name: String,
    /// Editing the page (otherwise only reading it).
    pub editing: bool,
}

#[derive(Deserialize, ToSchema)]
pub struct ViewingBody {
    pub editing: bool,
}

/// Reports that the caller has the page open (and whether they edit it), and answers with the
/// others who have it open. Called every few seconds while the page is on screen.
#[utoipa::path(put, operation_id = "putWikiPageViewing", path = "/pages/{id}/viewing", tag = "wiki",
    params(("id" = Uuid, Path)), request_body = ViewingBody,
    responses((status = 200, body = Vec<Viewer>), (status = 404)), security(("bearer" = [])))]
async fn put_viewing(
    State(s): State<AppState>,
    user: AuthUser,
    Path(page): Path<Uuid>,
    Json(b): Json<ViewingBody>,
) -> ApiResult<Json<Vec<Viewer>>> {
    // Editing needs edit access; with less, the caller is a reader whatever they report.
    let role = require_page_role(&s.db, user.id, page, Role::Viewer).await?;
    let editing = b.editing && role.role >= Role::Member;
    sqlx::query(
        "INSERT INTO page_viewers (page_id, user_id, editing, seen_at) VALUES ($1, $2, $3, now())
         ON CONFLICT (page_id, user_id) DO UPDATE SET editing = $3, seen_at = now()",
    )
    .bind(page)
    .bind(user.id)
    .bind(editing)
    .execute(&s.db)
    .await?;
    // Old rows of any page go now and then, so the table stays small.
    sqlx::query("DELETE FROM page_viewers WHERE seen_at < now() - interval '1 day'")
        .execute(&s.db)
        .await?;
    let rows: Vec<Viewer> = sqlx::query_as(
        "SELECT v.user_id,
                COALESCE(NULLIF(trim(u.first_name || ' ' || u.last_name), ''), u.email) AS name,
                v.editing
           FROM page_viewers v JOIN users u ON u.id = v.user_id
          WHERE v.page_id = $1 AND v.user_id <> $2
            AND v.seen_at > now() - make_interval(secs => $3::int)
          ORDER BY v.editing DESC, name",
    )
    .bind(page)
    .bind(user.id)
    .bind(PRESENT_SECS as i32)
    .fetch_all(&s.db)
    .await?;
    Ok(Json(rows))
}

/// The caller closed the page.
#[utoipa::path(delete, operation_id = "leaveWikiPage", path = "/pages/{id}/viewing", tag = "wiki",
    params(("id" = Uuid, Path)), responses((status = 200, body = super::OkOut)), security(("bearer" = [])))]
async fn leave_viewing(
    State(s): State<AppState>,
    user: AuthUser,
    Path(page): Path<Uuid>,
) -> ApiResult<Json<super::OkOut>> {
    sqlx::query("DELETE FROM page_viewers WHERE page_id = $1 AND user_id = $2")
        .bind(page)
        .bind(user.id)
        .execute(&s.db)
        .await?;
    Ok(Json(super::OkOut { ok: true }))
}

#[derive(Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct FolderQuery {
    /// The folder; leave out for the top of the space.
    pub parent_id: Option<Uuid>,
}

#[derive(Serialize, ToSchema)]
pub struct ItemViewer {
    /// The page or folder listed in the folder that the person is on, or in.
    pub item_id: Uuid,
    pub user_id: Uuid,
    pub name: String,
    pub editing: bool,
}

#[derive(sqlx::FromRow)]
struct ItemViewerRow {
    item_id: Uuid,
    page_id: Uuid,
    user_id: Uuid,
    name: String,
    editing: bool,
}

/// Who is on the pages listed in a folder, or somewhere below them (a person in a subfolder's page
/// counts for the subfolder). Only people on pages the caller may read are listed, and not the
/// caller.
#[utoipa::path(get, operation_id = "listFolderViewers", path = "/wiki/spaces/{id}/viewing", tag = "wiki",
    params(("id" = Uuid, Path), FolderQuery), responses((status = 200, body = Vec<ItemViewer>), (status = 404)), security(("bearer" = [])))]
async fn folder_viewing(
    State(s): State<AppState>,
    user: AuthUser,
    Path(space): Path<Uuid>,
    axum::extract::Query(q): axum::extract::Query<FolderQuery>,
) -> ApiResult<Json<Vec<ItemViewer>>> {
    require_wiki_space_role(&s.db, user.id, space, Role::Viewer).await?;
    let rows: Vec<ItemViewerRow> = sqlx::query_as(
        "WITH RECURSIVE tree AS (
             SELECT id, id AS item, 0 AS depth FROM pages
              WHERE space_id = $1 AND parent_id IS NOT DISTINCT FROM $2 AND deleted_at IS NULL
             UNION ALL
             SELECT p.id, t.item, t.depth + 1 FROM pages p JOIN tree t ON p.parent_id = t.id
              WHERE p.deleted_at IS NULL AND t.depth < 50
         )
         SELECT t.item AS item_id, v.page_id, v.user_id,
                COALESCE(NULLIF(trim(u.first_name || ' ' || u.last_name), ''), u.email) AS name,
                v.editing
           FROM tree t JOIN page_viewers v ON v.page_id = t.id JOIN users u ON u.id = v.user_id
          WHERE v.user_id <> $3 AND v.seen_at > now() - make_interval(secs => $4::int)
          ORDER BY v.editing DESC, name
          LIMIT 200",
    )
    .bind(space)
    .bind(q.parent_id)
    .bind(user.id)
    .bind(PRESENT_SECS as i32)
    .fetch_all(&s.db)
    .await?;
    // Page restrictions can hide a page from the caller: leave those people out.
    let mut readable = std::collections::HashMap::new();
    let mut out = Vec::new();
    for r in rows {
        let ok = match readable.get(&r.page_id) {
            Some(ok) => *ok,
            None => {
                let ok = require_page_role(&s.db, user.id, r.page_id, Role::Viewer)
                    .await
                    .is_ok();
                readable.insert(r.page_id, ok);
                ok
            }
        };
        if ok {
            out.push(ItemViewer {
                item_id: r.item_id,
                user_id: r.user_id,
                name: r.name,
                editing: r.editing,
            });
        }
    }
    Ok(Json(out))
}
