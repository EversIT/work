//! Forms: an intake form for a board. Anybody who can see the board fills it in and an issue is
//! created from the answers, in the name of the person who sent it. A form only ever sets the
//! fields it asks about, of the issue type it names, in the first column of the board.

use axum::{
    extract::{Path, State},
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sqlx::types::Json as SqlJson;
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use super::card_types::{fields_for_card_type, FieldOut};
use super::cards::{create_card_in_list, CreateCardBody};
use super::OkOut;
use crate::{
    error::{ApiError, ApiResult},
    security::auth::AuthUser,
    security::authz::{require_list_role, Role},
    state::AppState,
    util::short,
};

const MAX_FORMS: i64 = 50;
const MAX_QUESTIONS: usize = 40;

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_forms, create_form))
        .routes(routes!(get_form, update_form, delete_form))
        .routes(routes!(submit_form))
}

#[derive(Serialize, Deserialize, ToSchema, Clone)]
pub struct Question {
    /// The slug of a field of the issue type.
    pub slug: String,
    #[serde(default)]
    pub required: bool,
    /// Replaces the field's name in the form.
    #[serde(default)]
    pub label: Option<String>,
    /// A line of help under the question.
    #[serde(default)]
    pub help: Option<String>,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct FormOut {
    pub id: Uuid,
    pub list_id: Uuid,
    pub name: String,
    pub intro: String,
    pub card_type_id: Option<Uuid>,
    #[schema(value_type = Vec<Question>)]
    pub questions: SqlJson<Vec<Question>>,
    pub enabled: bool,
    pub submissions: i32,
    pub created_at: DateTime<Utc>,
}

const COLS: &str =
    "id, list_id, name, intro, card_type_id, questions, enabled, submissions, created_at";

async fn form_row(s: &AppState, id: Uuid) -> ApiResult<FormOut> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLS} FROM forms WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&s.db)
    .await?
    .ok_or(ApiError::NotFound)
}

/// A form with the caller's role on its board; a form the caller may not see is not found.
async fn form_for(
    s: &AppState,
    user: &AuthUser,
    id: Uuid,
    min: Role,
) -> ApiResult<(FormOut, crate::security::authz::Scope)> {
    let f = form_row(s, id).await?;
    let scope = require_list_role(&s.db, user.id, f.list_id, min).await?;
    Ok((f, scope))
}

#[utoipa::path(get, operation_id = "listForms", path = "/lists/{id}/forms", tag = "forms",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<FormOut>), (status = 404)), security(("bearer" = [])))]
async fn list_forms(
    State(s): State<AppState>,
    user: AuthUser,
    Path(list): Path<Uuid>,
) -> ApiResult<Json<Vec<FormOut>>> {
    let scope = require_list_role(&s.db, user.id, list, Role::Viewer).await?;
    let admin =
        crate::security::authz::require_role(&s.db, user.id, scope.project_id, Role::Viewer)
            .await?
            >= Role::Admin;
    // Everybody sees the forms that are open; managers also the ones that are switched off.
    let rows = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLS} FROM forms WHERE list_id = $1 AND ($2 OR enabled) ORDER BY created_at LIMIT {MAX_FORMS}"
    )))
    .bind(list)
    .bind(admin)
    .fetch_all(&s.db)
    .await?;
    Ok(Json(rows))
}

#[derive(Deserialize, ToSchema)]
pub struct FormBody {
    pub name: Option<String>,
    pub intro: Option<String>,
    pub card_type_id: Option<Uuid>,
    pub questions: Option<Vec<Question>>,
    pub enabled: Option<bool>,
}

/// The issue type the form creates, its fields, and that every question names one of them.
async fn check(
    s: &AppState,
    scope: &crate::security::authz::Scope,
    list: Uuid,
    card_type: Option<Uuid>,
    b: &FormBody,
) -> ApiResult<()> {
    if let Some(n) = &b.name {
        short(n, 100, "name")?;
    }
    if b.intro.as_deref().is_some_and(|i| i.chars().count() > 2000) {
        return Err(ApiError::BadRequest("intro too long".into()));
    }
    let ct = match card_type {
        Some(ct) => ct,
        None => {
            let d: (Option<Uuid>,) =
                sqlx::query_as("SELECT default_card_type_id FROM lists WHERE id = $1")
                    .bind(list)
                    .fetch_one(&s.db)
                    .await?;
            d.0.ok_or_else(|| ApiError::BadRequest("the board has no issue type".into()))?
        }
    };
    let ok: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM card_types WHERE id = $1 AND workspace_id = $2 AND deleted_at IS NULL)",
    )
    .bind(ct)
    .bind(scope.workspace_id)
    .fetch_one(&s.db)
    .await?;
    if !ok {
        return Err(ApiError::BadRequest("unknown issue type".into()));
    }
    if let Some(qs) = &b.questions {
        if qs.len() > MAX_QUESTIONS {
            return Err(ApiError::BadRequest("too many questions".into()));
        }
        let fields = fields_for_card_type(&s.db, scope.workspace_id, ct).await?;
        let mut seen = std::collections::HashSet::new();
        for q in qs {
            if !fields.iter().any(|f| f.slug == q.slug) || !seen.insert(q.slug.clone()) {
                return Err(ApiError::BadRequest(format!(
                    "`{}` is not a (single) field of the issue type",
                    q.slug
                )));
            }
            for t in [&q.label, &q.help].into_iter().flatten() {
                if t.chars().count() > 300 {
                    return Err(ApiError::BadRequest("a question text is too long".into()));
                }
            }
        }
    }
    Ok(())
}

#[utoipa::path(post, operation_id = "createForm", path = "/lists/{id}/forms", tag = "forms",
    params(("id" = Uuid, Path)), request_body = FormBody,
    responses((status = 200, body = FormOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn create_form(
    State(s): State<AppState>,
    user: AuthUser,
    Path(list): Path<Uuid>,
    Json(b): Json<FormBody>,
) -> ApiResult<Json<FormOut>> {
    let scope = require_list_role(&s.db, user.id, list, Role::Admin).await?;
    let name = b
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .ok_or_else(|| ApiError::BadRequest("name is required".into()))?;
    check(&s, &scope, list, b.card_type_id, &b).await?;
    let (n,): (i64,) = sqlx::query_as("SELECT count(*) FROM forms WHERE list_id = $1")
        .bind(list)
        .fetch_one(&s.db)
        .await?;
    if n >= MAX_FORMS {
        return Err(ApiError::BadRequest("too many forms".into()));
    }
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO forms (id, list_id, name, intro, card_type_id, questions, enabled) VALUES ($1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(id)
    .bind(list)
    .bind(name)
    .bind(b.intro.as_deref().unwrap_or("").trim())
    .bind(b.card_type_id)
    .bind(SqlJson(b.questions.clone().unwrap_or_default()))
    .bind(b.enabled.unwrap_or(true))
    .execute(&s.db)
    .await?;
    form_row(&s, id).await.map(Json)
}

#[utoipa::path(patch, operation_id = "updateForm", path = "/forms/{id}", tag = "forms",
    params(("id" = Uuid, Path)), request_body = FormBody,
    responses((status = 200, body = FormOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn update_form(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<FormBody>,
) -> ApiResult<Json<FormOut>> {
    let (cur, scope) = form_for(&s, &user, id, Role::Admin).await?;
    if b.name.as_deref().is_some_and(|n| n.trim().is_empty()) {
        return Err(ApiError::BadRequest("name is required".into()));
    }
    let ct = b.card_type_id.or(cur.card_type_id);
    // A new issue type needs questions of its own: old ones may name fields it does not have.
    let merged = FormBody {
        questions: b
            .questions
            .clone()
            .or_else(|| Some(cur.questions.0.clone())),
        name: b.name.clone(),
        intro: b.intro.clone(),
        card_type_id: b.card_type_id,
        enabled: b.enabled,
    };
    check(&s, &scope, cur.list_id, ct, &merged).await?;
    sqlx::query(
        "UPDATE forms SET name = COALESCE($2, name), intro = COALESCE($3, intro),
                card_type_id = COALESCE($4, card_type_id), questions = COALESCE($5, questions),
                enabled = COALESCE($6, enabled) WHERE id = $1",
    )
    .bind(id)
    .bind(b.name.as_deref().map(str::trim))
    .bind(b.intro.as_deref().map(str::trim))
    .bind(b.card_type_id)
    .bind(b.questions.map(SqlJson))
    .bind(b.enabled)
    .execute(&s.db)
    .await?;
    form_row(&s, id).await.map(Json)
}

#[utoipa::path(delete, operation_id = "deleteForm", path = "/forms/{id}", tag = "forms",
    params(("id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn delete_form(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    form_for(&s, &user, id, Role::Admin).await?;
    sqlx::query("DELETE FROM forms WHERE id = $1")
        .bind(id)
        .execute(&s.db)
        .await?;
    Ok(Json(OkOut { ok: true }))
}

#[derive(Serialize, ToSchema)]
pub struct FormQuestion {
    pub field: FieldOut,
    pub required: bool,
    pub label: String,
    pub help: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct FormView {
    pub id: Uuid,
    pub name: String,
    pub intro: String,
    pub enabled: bool,
    pub list_name: String,
    /// The title question first, then the questions of the form.
    pub questions: Vec<FormQuestion>,
}

/// The form with its questions as fields, ready to render. Only for a form that is open (or for
/// its managers).
#[utoipa::path(get, operation_id = "getForm", path = "/forms/{id}", tag = "forms",
    params(("id" = Uuid, Path)), responses((status = 200, body = FormView), (status = 404)), security(("bearer" = [])))]
async fn get_form(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<FormView>> {
    let (f, scope) = form_for(&s, &user, id, Role::Viewer).await?;
    let admin =
        crate::security::authz::require_role(&s.db, user.id, scope.project_id, Role::Viewer)
            .await?
            >= Role::Admin;
    if !f.enabled && !admin {
        return Err(ApiError::NotFound);
    }
    let (list_name,): (String,) = sqlx::query_as("SELECT name FROM lists WHERE id = $1")
        .bind(f.list_id)
        .fetch_one(&s.db)
        .await?;
    let ct = card_type_of(&s, &f).await?;
    let fields = fields_for_card_type(&s.db, scope.workspace_id, ct).await?;
    let mut out = Vec::new();
    if let Some(title) = fields.iter().find(|x| x.is_title).cloned() {
        if !f.questions.0.iter().any(|q| q.slug == title.slug) {
            out.push(FormQuestion {
                label: title.name.clone(),
                field: title,
                required: true,
                help: None,
            });
        }
    }
    for q in &f.questions.0 {
        if let Some(field) = fields.iter().find(|x| x.slug == q.slug).cloned() {
            out.push(FormQuestion {
                required: q.required || field.is_title,
                label: q
                    .label
                    .clone()
                    .filter(|l| !l.is_empty())
                    .unwrap_or_else(|| field.name.clone()),
                help: q.help.clone().filter(|h| !h.is_empty()),
                field,
            });
        }
    }
    Ok(Json(FormView {
        id: f.id,
        name: f.name,
        intro: f.intro,
        enabled: f.enabled,
        list_name,
        questions: out,
    }))
}

async fn card_type_of(s: &AppState, f: &FormOut) -> ApiResult<Uuid> {
    match f.card_type_id {
        Some(ct) => Ok(ct),
        None => {
            let d: (Option<Uuid>,) =
                sqlx::query_as("SELECT default_card_type_id FROM lists WHERE id = $1")
                    .bind(f.list_id)
                    .fetch_one(&s.db)
                    .await?;
            d.0.ok_or_else(|| ApiError::BadRequest("the board has no issue type".into()))
        }
    }
}

#[derive(Deserialize, ToSchema)]
pub struct Submission {
    /// Answers by field slug.
    #[schema(value_type = Object)]
    pub answers: Map<String, Value>,
}

#[derive(Serialize, ToSchema)]
pub struct Submitted {
    pub card_id: Uuid,
    pub key: String,
}

fn empty(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::String(s) => s.trim().is_empty(),
        Value::Array(a) => a.is_empty(),
        _ => false,
    }
}

/// Creates an issue from the answers, as the person who sends them.
#[utoipa::path(post, operation_id = "submitForm", path = "/forms/{id}/submissions", tag = "forms",
    params(("id" = Uuid, Path)), request_body = Submission,
    responses((status = 200, body = Submitted), (status = 400), (status = 404)), security(("bearer" = [])))]
async fn submit_form(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<Submission>,
) -> ApiResult<Json<Submitted>> {
    let (f, scope) = form_for(&s, &user, id, Role::Viewer).await?;
    if !f.enabled {
        return Err(ApiError::NotFound);
    }
    let ct = card_type_of(&s, &f).await?;
    let fields = fields_for_card_type(&s.db, scope.workspace_id, ct).await?;
    let title = fields.iter().find(|x| x.is_title).map(|x| x.slug.clone());
    let asked =
        |slug: &str| f.questions.0.iter().any(|q| q.slug == slug) || title.as_deref() == Some(slug);
    // Only what the form asks for, and everything it requires.
    if let Some(extra) = b.answers.keys().find(|k| !asked(k)) {
        return Err(ApiError::BadRequest(format!(
            "`{extra}` is not asked by this form"
        )));
    }
    for q in &f.questions.0 {
        if q.required && b.answers.get(&q.slug).is_none_or(empty) {
            return Err(ApiError::BadRequest(format!("`{}` is required", q.slug)));
        }
    }
    if let Some(t) = &title {
        if b.answers.get(t).is_none_or(empty) {
            return Err(ApiError::BadRequest("the summary is required".into()));
        }
    }
    let data: Map<String, Value> = b.answers.into_iter().filter(|(_, v)| !empty(v)).collect();
    let card = create_card_in_list(
        &s,
        f.list_id,
        &scope,
        CreateCardBody {
            card_type_id: Some(ct),
            data,
            stage_id: None,
            parent_id: None,
        },
        Some(user.id),
        false,
        0,
    )
    .await?;
    sqlx::query("UPDATE forms SET submissions = submissions + 1 WHERE id = $1")
        .bind(id)
        .execute(&s.db)
        .await?;
    Ok(Json(Submitted {
        card_id: card.id,
        key: card.key,
    }))
}
