//! Checklists: on an issue, or a person's own to-do lists. Items can be ticked,
//! given a due date and someone to do them; `/me/tasks` gathers what is someone's to do.

use axum::{
    extract::{Path, Query, State},
    Json,
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use super::OkOut;
use crate::{
    error::{ApiError, ApiResult},
    security::auth::AuthUser,
    security::authz::{require_card_role, visible_cards_sql, Role},
    state::AppState,
};

const MAX_LISTS: i64 = 50;
const MAX_ITEMS: i64 = 500;

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(card_checklists, create_card_checklist))
        .routes(routes!(my_checklists, create_my_checklist))
        .routes(routes!(update_checklist, delete_checklist))
        .routes(routes!(create_item))
        .routes(routes!(reorder_items))
        .routes(routes!(update_item, delete_item))
        .routes(routes!(my_tasks))
}

fn bad(m: impl Into<String>) -> ApiError {
    ApiError::BadRequest(m.into())
}

#[derive(Serialize, ToSchema, sqlx::FromRow, Clone)]
pub struct ChecklistItemOut {
    pub id: Uuid,
    pub checklist_id: Uuid,
    pub text: String,
    pub done: bool,
    pub done_at: Option<DateTime<Utc>>,
    pub due_date: Option<NaiveDate>,
    pub assignee_id: Option<Uuid>,
    pub sort_order: i32,
}

#[derive(Serialize, ToSchema)]
pub struct ChecklistOut {
    pub id: Uuid,
    /// The issue it is on; `null` for a person's own list.
    pub card_id: Option<Uuid>,
    pub title: String,
    pub sort_order: i32,
    pub items: Vec<ChecklistItemOut>,
}

const ITEM_COLS: &str =
    "i.id, i.checklist_id, i.text, i.done, i.done_at, i.due_date, i.assignee_id, i.sort_order";

/// Lists with their items, in order.
async fn load(s: &AppState, filter: &str, id: Uuid) -> ApiResult<Vec<ChecklistOut>> {
    let lists: Vec<(Uuid, Option<Uuid>, String, i32)> =
        sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT id, card_id, title, sort_order FROM checklists WHERE {filter} = $1
              ORDER BY sort_order, created_at"
        )))
        .bind(id)
        .fetch_all(&s.db)
        .await?;
    let ids: Vec<Uuid> = lists.iter().map(|l| l.0).collect();
    let items: Vec<ChecklistItemOut> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ITEM_COLS} FROM checklist_items i WHERE i.checklist_id = ANY($1)
          ORDER BY i.sort_order, i.created_at"
    )))
    .bind(&ids)
    .fetch_all(&s.db)
    .await?;
    Ok(lists
        .into_iter()
        .map(|(id, card_id, title, sort_order)| ChecklistOut {
            id,
            card_id,
            title,
            sort_order,
            items: items
                .iter()
                .filter(|i| i.checklist_id == id)
                .cloned()
                .collect(),
        })
        .collect())
}

async fn load_one(s: &AppState, id: Uuid) -> ApiResult<ChecklistOut> {
    load(s, "id", id).await?.pop().ok_or(ApiError::NotFound)
}

/// Who may see (`Viewer`) or change (`Member`) a checklist: the people of its issue, or its owner.
/// Returns the issue's project, for an issue's list.
async fn allow(s: &AppState, user: Uuid, checklist: Uuid, role: Role) -> ApiResult<Option<Uuid>> {
    let row: Option<(Option<Uuid>, Option<Uuid>)> =
        sqlx::query_as("SELECT card_id, owner_id FROM checklists WHERE id = $1")
            .bind(checklist)
            .fetch_optional(&s.db)
            .await?;
    match row.ok_or(ApiError::NotFound)? {
        (Some(card), _) => Ok(Some(
            require_card_role(&s.db, user, card, role).await?.project_id,
        )),
        (None, Some(owner)) if owner == user => Ok(None),
        _ => Err(ApiError::NotFound),
    }
}

fn title_of(t: &str) -> ApiResult<String> {
    let t = t.trim();
    if t.is_empty() || t.chars().count() > 200 {
        return Err(bad("title must be 1 to 200 characters"));
    }
    Ok(t.to_owned())
}

fn text_of(t: &str) -> ApiResult<String> {
    let t = t.trim();
    if t.is_empty() || t.chars().count() > 1000 {
        return Err(bad("text must be 1 to 1000 characters"));
    }
    Ok(t.to_owned())
}

/// On an issue's list, someone to do an item must be in the issue's project; on one's own list,
/// only oneself.
async fn check_assignee(
    s: &AppState,
    user: Uuid,
    project: Option<Uuid>,
    assignee: Uuid,
) -> ApiResult<()> {
    let ok = match project {
        Some(p) => sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM project_members WHERE project_id = $1 AND user_id = $2)",
        )
        .bind(p)
        .bind(assignee)
        .fetch_one(&s.db)
        .await?,
        None => assignee == user,
    };
    if ok {
        Ok(())
    } else {
        Err(bad("assignee_id is not someone who can work on this"))
    }
}

#[derive(Deserialize, ToSchema)]
pub struct ChecklistBody {
    pub title: String,
}

async fn insert_list(
    s: &AppState,
    user: Uuid,
    card: Option<Uuid>,
    owner: Option<Uuid>,
    title: &str,
) -> ApiResult<ChecklistOut> {
    let title = title_of(title)?;
    let (count, next): (i64, i32) = sqlx::query_as(
        "SELECT count(*), COALESCE(max(sort_order), 0) + 100 FROM checklists
          WHERE card_id IS NOT DISTINCT FROM $1 AND owner_id IS NOT DISTINCT FROM $2",
    )
    .bind(card)
    .bind(owner)
    .fetch_one(&s.db)
    .await?;
    if count >= MAX_LISTS {
        return Err(bad(format!("at most {MAX_LISTS} checklists")));
    }
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO checklists (id, card_id, owner_id, title, sort_order, created_by)
         VALUES ($1,$2,$3,$4,$5,$6)",
    )
    .bind(id)
    .bind(card)
    .bind(owner)
    .bind(&title)
    .bind(next)
    .bind(user)
    .execute(&s.db)
    .await?;
    load_one(s, id).await
}

#[utoipa::path(get, operation_id = "listCardChecklists", path = "/cards/{id}/checklists", tag = "checklists",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<ChecklistOut>), (status = 404)), security(("bearer" = [])))]
pub(super) async fn card_checklists(
    State(s): State<AppState>,
    user: AuthUser,
    Path(card): Path<Uuid>,
) -> ApiResult<Json<Vec<ChecklistOut>>> {
    require_card_role(&s.db, user.id, card, Role::Viewer).await?;
    load(&s, "card_id", card).await.map(Json)
}

#[utoipa::path(post, operation_id = "createCardChecklist", path = "/cards/{id}/checklists", tag = "checklists",
    params(("id" = Uuid, Path)), request_body = ChecklistBody,
    responses((status = 200, body = ChecklistOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
pub(super) async fn create_card_checklist(
    State(s): State<AppState>,
    user: AuthUser,
    Path(card): Path<Uuid>,
    Json(b): Json<ChecklistBody>,
) -> ApiResult<Json<ChecklistOut>> {
    require_card_role(&s.db, user.id, card, Role::Member).await?;
    insert_list(&s, user.id, Some(card), None, &b.title)
        .await
        .map(Json)
}

#[utoipa::path(get, operation_id = "listMyChecklists", path = "/me/checklists", tag = "checklists",
    responses((status = 200, body = Vec<ChecklistOut>)), security(("bearer" = [])))]
pub(super) async fn my_checklists(
    State(s): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<Vec<ChecklistOut>>> {
    load(&s, "owner_id", user.id).await.map(Json)
}

#[utoipa::path(post, operation_id = "createMyChecklist", path = "/me/checklists", tag = "checklists",
    request_body = ChecklistBody, responses((status = 200, body = ChecklistOut), (status = 400)), security(("bearer" = [])))]
pub(super) async fn create_my_checklist(
    State(s): State<AppState>,
    user: AuthUser,
    Json(b): Json<ChecklistBody>,
) -> ApiResult<Json<ChecklistOut>> {
    insert_list(&s, user.id, None, Some(user.id), &b.title)
        .await
        .map(Json)
}

#[derive(Deserialize, ToSchema)]
pub struct ChecklistPatch {
    pub title: Option<String>,
    pub sort_order: Option<i32>,
}

#[utoipa::path(patch, operation_id = "updateChecklist", path = "/checklists/{id}", tag = "checklists",
    params(("id" = Uuid, Path)), request_body = ChecklistPatch,
    responses((status = 200, body = ChecklistOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn update_checklist(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<ChecklistPatch>,
) -> ApiResult<Json<ChecklistOut>> {
    allow(&s, user.id, id, Role::Member).await?;
    let title = b.title.as_deref().map(title_of).transpose()?;
    sqlx::query(
        "UPDATE checklists SET title = COALESCE($2, title), sort_order = COALESCE($3, sort_order)
          WHERE id = $1",
    )
    .bind(id)
    .bind(title)
    .bind(b.sort_order)
    .execute(&s.db)
    .await?;
    load_one(&s, id).await.map(Json)
}

#[utoipa::path(delete, operation_id = "deleteChecklist", path = "/checklists/{id}", tag = "checklists",
    params(("id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn delete_checklist(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    allow(&s, user.id, id, Role::Member).await?;
    sqlx::query("DELETE FROM checklists WHERE id = $1")
        .bind(id)
        .execute(&s.db)
        .await?;
    Ok(Json(OkOut { ok: true }))
}

#[derive(Deserialize, ToSchema)]
pub struct ItemBody {
    pub text: String,
    pub due_date: Option<NaiveDate>,
    pub assignee_id: Option<Uuid>,
}

#[utoipa::path(post, operation_id = "createChecklistItem", path = "/checklists/{id}/items", tag = "checklists",
    params(("id" = Uuid, Path)), request_body = ItemBody,
    responses((status = 200, body = ChecklistItemOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
pub(super) async fn create_item(
    State(s): State<AppState>,
    user: AuthUser,
    Path(list): Path<Uuid>,
    Json(b): Json<ItemBody>,
) -> ApiResult<Json<ChecklistItemOut>> {
    let project = allow(&s, user.id, list, Role::Member).await?;
    let text = text_of(&b.text)?;
    if let Some(a) = b.assignee_id {
        check_assignee(&s, user.id, project, a).await?;
    }
    let (count, next): (i64, i32) = sqlx::query_as(
        "SELECT count(*), COALESCE(max(sort_order), 0) + 100 FROM checklist_items WHERE checklist_id = $1",
    )
    .bind(list)
    .fetch_one(&s.db)
    .await?;
    if count >= MAX_ITEMS {
        return Err(bad(format!("at most {MAX_ITEMS} items in a checklist")));
    }
    let row = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO checklist_items AS i (id, checklist_id, text, due_date, assignee_id, sort_order, created_by)
         VALUES ($1,$2,$3,$4,$5,$6,$7) RETURNING {ITEM_COLS}"
    )))
    .bind(Uuid::new_v4())
    .bind(list)
    .bind(&text)
    .bind(b.due_date)
    .bind(b.assignee_id)
    .bind(next)
    .bind(user.id)
    .fetch_one(&s.db)
    .await?;
    Ok(Json(row))
}

/// A field that may be left out (unchanged), `null` (cleared) or a value.
fn present<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

#[derive(Deserialize, ToSchema)]
pub struct ItemPatch {
    pub text: Option<String>,
    pub done: Option<bool>,
    /// `null` clears it; left out keeps it.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<NaiveDate>)]
    pub due_date: Option<Option<NaiveDate>>,
    /// `null` clears it; left out keeps it.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<Uuid>)]
    pub assignee_id: Option<Option<Uuid>>,
}

async fn item_list(s: &AppState, item: Uuid) -> ApiResult<Uuid> {
    sqlx::query_scalar("SELECT checklist_id FROM checklist_items WHERE id = $1")
        .bind(item)
        .fetch_optional(&s.db)
        .await?
        .ok_or(ApiError::NotFound)
}

#[utoipa::path(patch, operation_id = "updateChecklistItem", path = "/checklist-items/{id}", tag = "checklists",
    params(("id" = Uuid, Path)), request_body = ItemPatch,
    responses((status = 200, body = ChecklistItemOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
pub(super) async fn update_item(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<ItemPatch>,
) -> ApiResult<Json<ChecklistItemOut>> {
    let list = item_list(&s, id).await?;
    let project = allow(&s, user.id, list, Role::Member).await?;
    let text = b.text.as_deref().map(text_of).transpose()?;
    if let Some(Some(a)) = b.assignee_id {
        check_assignee(&s, user.id, project, a).await?;
    }
    let row = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE checklist_items AS i SET
            text = COALESCE($2, text),
            done = COALESCE($3, done),
            done_at = CASE WHEN $3 IS NULL THEN done_at WHEN $3 THEN COALESCE(done_at, now()) ELSE NULL END,
            done_by = CASE WHEN $3 IS NULL THEN done_by WHEN $3 THEN COALESCE(done_by, $8) ELSE NULL END,
            due_date = CASE WHEN $4 THEN $5 ELSE due_date END,
            assignee_id = CASE WHEN $6 THEN $7 ELSE assignee_id END
          WHERE id = $1 RETURNING {ITEM_COLS}"
    )))
    .bind(id)
    .bind(text)
    .bind(b.done)
    .bind(b.due_date.is_some())
    .bind(b.due_date.flatten())
    .bind(b.assignee_id.is_some())
    .bind(b.assignee_id.flatten())
    .bind(user.id)
    .fetch_one(&s.db)
    .await?;
    Ok(Json(row))
}

#[utoipa::path(delete, operation_id = "deleteChecklistItem", path = "/checklist-items/{id}", tag = "checklists",
    params(("id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn delete_item(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    let list = item_list(&s, id).await?;
    allow(&s, user.id, list, Role::Member).await?;
    sqlx::query("DELETE FROM checklist_items WHERE id = $1")
        .bind(id)
        .execute(&s.db)
        .await?;
    Ok(Json(OkOut { ok: true }))
}

#[derive(Deserialize, ToSchema)]
pub struct ItemOrder {
    /// The items in their new order; they may come from another checklist the person can change
    /// (an item dragged over).
    pub ids: Vec<Uuid>,
}

#[utoipa::path(put, operation_id = "reorderChecklistItems", path = "/checklists/{id}/items/order", tag = "checklists",
    params(("id" = Uuid, Path)), request_body = ItemOrder,
    responses((status = 200, body = ChecklistOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn reorder_items(
    State(s): State<AppState>,
    user: AuthUser,
    Path(list): Path<Uuid>,
    Json(b): Json<ItemOrder>,
) -> ApiResult<Json<ChecklistOut>> {
    let project = allow(&s, user.id, list, Role::Member).await?;
    if b.ids.len() as i64 > MAX_ITEMS {
        return Err(bad("too many items"));
    }
    // Items from another list come over only from a list in the same place (the same issue's
    // project, or one's own lists), so nothing moves where its people could not see it.
    for id in &b.ids {
        let from = item_list(&s, *id).await?;
        if from != list && allow(&s, user.id, from, Role::Member).await? != project {
            return Err(bad(
                "an item can only move between checklists of the same place",
            ));
        }
    }
    let mut tx = s.db.begin().await?;
    for (i, id) in b.ids.iter().enumerate() {
        sqlx::query("UPDATE checklist_items SET checklist_id = $2, sort_order = $3 WHERE id = $1")
            .bind(id)
            .bind(list)
            .bind((i as i32 + 1) * 100)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    load_one(&s, list).await.map(Json)
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct TasksQuery {
    /// Include ticked items (of the last 30 days).
    pub include_done: Option<bool>,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct TaskOut {
    pub id: Uuid,
    pub checklist_id: Uuid,
    pub checklist_title: String,
    pub text: String,
    pub done: bool,
    pub done_at: Option<DateTime<Utc>>,
    pub due_date: Option<NaiveDate>,
    pub assignee_id: Option<Uuid>,
    pub sort_order: i32,
    /// The issue the item is on (`null` for one's own lists), with its key and title.
    pub card_id: Option<Uuid>,
    pub card_key: Option<String>,
    pub card_title: Option<String>,
}

/// What someone has to do: the items of their own lists, and the items of issues given to them.
#[utoipa::path(get, operation_id = "listMyTasks", path = "/me/tasks", tag = "checklists",
    params(TasksQuery), responses((status = 200, body = Vec<TaskOut>)), security(("bearer" = [])))]
pub(super) async fn my_tasks(
    State(s): State<AppState>,
    user: AuthUser,
    Query(q): Query<TasksQuery>,
) -> ApiResult<Json<Vec<TaskOut>>> {
    // Issues are those the person can still see: a member of the project, and of a board of it
    // (or an administrator of the project).
    let vis = visible_cards_sql("c", 99, 1).replace("$99", "(pm.role IN ('owner', 'admin'))");
    let sql = format!(
        "SELECT i.id, i.checklist_id, l.title AS checklist_title, i.text, i.done, i.done_at,
                i.due_date, i.assignee_id, i.sort_order, c.id AS card_id,
                w.key_prefix || '-' || c.number AS card_key,
                (SELECT c.data ->> f.slug FROM fields f
                  WHERE f.is_title AND f.deleted_at IS NULL
                    AND (f.card_type_id = c.card_type_id OR f.card_type_id IS NULL) LIMIT 1) AS card_title
           FROM checklist_items i
           JOIN checklists l ON l.id = i.checklist_id
           LEFT JOIN cards c ON c.id = l.card_id AND c.deleted_at IS NULL
           LEFT JOIN workspaces w ON w.id = c.workspace_id
           LEFT JOIN project_members pm ON pm.project_id = w.project_id AND pm.user_id = $1
          WHERE (NOT i.done OR ($2 AND i.done_at > now() - interval '30 days'))
            AND ((l.owner_id = $1)
              OR (i.assignee_id = $1 AND c.id IS NOT NULL AND pm.user_id IS NOT NULL AND {vis}))
          ORDER BY i.done, i.due_date NULLS LAST, l.sort_order, i.sort_order
          LIMIT 1000"
    );
    let include_done = q.include_done.unwrap_or(false);
    let rows = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(user.id)
        .bind(include_done)
        .fetch_all(&s.db)
        .await?;
    Ok(Json(rows))
}
