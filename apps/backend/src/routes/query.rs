//! Searching issues with the query language, checking queries as they are typed, what a query
//! can name (for the editor's suggestions), and saved filters.

use axum::{
    extract::{Path, State},
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{Postgres, QueryBuilder};
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use super::{
    cards::{CardOut, CARD_COLS},
    OkOut,
};
use crate::{
    domain::query::{
        self,
        catalog::Catalog,
        compile::{resolve, Resolved, Sys, SYSTEM_FIELDS},
        syntax::{Ident, QueryError, Span},
    },
    error::{ApiError, ApiResult},
    security::auth::AuthUser,
    security::authz::{require_membership, visible_cards_sql, Role},
    state::AppState,
    util::short,
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(query_issues))
        .routes(routes!(validate_query))
        .routes(routes!(query_catalog))
        .routes(routes!(list_filters, create_filter))
        .routes(routes!(update_filter, delete_filter))
        .routes(routes!(favourite_filter, unfavourite_filter))
}

fn bad(msg: impl Into<String>) -> ApiError {
    ApiError::BadRequest(msg.into())
}

// ---- searching -----------------------------------------------------------------------------------

#[derive(Deserialize, ToSchema)]
pub struct IssueQueryBody {
    /// The query, such as `project = WEB AND status != Done ORDER BY priority DESC`. Empty: all
    /// issues the caller can see.
    pub query: String,
    /// Index of the first issue to return (default 0).
    pub start_at: Option<i64>,
    /// At most this many issues (default 50, at most 100).
    pub limit: Option<i64>,
}

#[derive(Serialize, ToSchema)]
pub struct IssueQueryOut {
    pub issues: Vec<CardOut>,
    /// Issues matching the query in all.
    pub total: i64,
    pub start_at: i64,
    pub limit: i64,
}

#[derive(sqlx::FromRow)]
struct Row {
    #[sqlx(flatten)]
    card: CardOut,
    total: i64,
}

/// A slow query stops after this long instead of holding a connection.
const STATEMENT_TIMEOUT: &str = "SET LOCAL statement_timeout = '10s'";

#[utoipa::path(post, operation_id = "queryIssues", path = "/projects/{id}/issues/query", tag = "query",
    params(("id" = Uuid, Path)), request_body = IssueQueryBody,
    responses((status = 200, body = IssueQueryOut), (status = 400), (status = 404)), security(("bearer" = [])))]
pub(crate) async fn query_issues(
    State(s): State<AppState>,
    user: AuthUser,
    Path(project_id): Path<Uuid>,
    Json(b): Json<IssueQueryBody>,
) -> ApiResult<Json<IssueQueryOut>> {
    let (role, _) = require_membership(&s.db, user.id, project_id, Role::Viewer).await?;
    let start_at = b.start_at.unwrap_or(0);
    let limit = b.limit.unwrap_or(50);
    if !(0..=10_000).contains(&start_at) || !(1..=100).contains(&limit) {
        return Err(bad("start_at must be 0-10000 and limit 1-100"));
    }
    let cat = query::catalog_for(&s.db, user.id, project_id).await?;
    let compiled = query::compile(&cat, &b.query)?;

    // $1 and $2 are the caller's admin flag and id, which the visibility rule refers to.
    let mut qb = QueryBuilder::<Postgres>::new(format!(
        "SELECT {CARD_COLS}, count(*) OVER () AS total FROM cards c WHERE "
    ));
    qb.push_bind(role >= Role::Admin)
        .push("::bool IS NOT NULL AND ")
        .push_bind(user.id)
        .push("::uuid IS NOT NULL AND c.deleted_at IS NULL AND c.workspace_id = ANY(")
        .push_bind(cat.workspaces.iter().map(|w| w.id).collect::<Vec<_>>())
        .push(") AND ")
        .push(visible_cards_sql("c", 1, 2));
    if let Some(cond) = compiled.condition {
        qb.push(" AND ");
        cond.render(&mut qb);
    }
    compiled.order.render(&mut qb);
    qb.push(" LIMIT ")
        .push_bind(limit)
        .push(" OFFSET ")
        .push_bind(start_at);

    let mut tx = s.db.begin().await?;
    sqlx::query(STATEMENT_TIMEOUT).execute(&mut *tx).await?;
    let rows: Vec<Row> = qb
        .build_query_as()
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| match &e {
            sqlx::Error::Database(d) if d.code().as_deref() == Some("57014") => {
                bad("the query took too long: narrow it down, for example with project or status")
            }
            _ => e.into(),
        })?;
    tx.commit().await?;
    // Past the last match there is no row to carry the count.
    let total = match rows.first() {
        Some(r) => r.total,
        None if start_at == 0 => 0,
        None => count_only(&s, &b.query, &cat, role, user.id).await?,
    };
    Ok(Json(IssueQueryOut {
        issues: rows.into_iter().map(|r| r.card).collect(),
        total,
        start_at,
        limit,
    }))
}

async fn count_only(
    s: &AppState,
    src: &str,
    cat: &Catalog,
    role: Role,
    user_id: Uuid,
) -> ApiResult<i64> {
    let compiled = query::compile(cat, src)?;
    let mut qb = QueryBuilder::<Postgres>::new("SELECT count(*) FROM cards c WHERE ");
    qb.push_bind(role >= Role::Admin)
        .push("::bool IS NOT NULL AND ")
        .push_bind(user_id)
        .push("::uuid IS NOT NULL AND c.deleted_at IS NULL AND c.workspace_id = ANY(")
        .push_bind(cat.workspaces.iter().map(|w| w.id).collect::<Vec<_>>())
        .push(") AND ")
        .push(visible_cards_sql("c", 1, 2));
    if let Some(cond) = compiled.condition {
        qb.push(" AND ");
        cond.render(&mut qb);
    }
    let mut tx = s.db.begin().await?;
    sqlx::query(STATEMENT_TIMEOUT).execute(&mut *tx).await?;
    let (n,): (i64,) = qb.build_query_as().fetch_one(&mut *tx).await?;
    tx.commit().await?;
    Ok(n)
}

// ---- checking ------------------------------------------------------------------------------------

#[derive(Deserialize, ToSchema)]
pub struct ValidateQueryBody {
    pub query: String,
}

#[derive(Serialize, ToSchema)]
pub struct ValidateQueryOut {
    pub valid: bool,
    /// The first mistake, with the character range it is about.
    pub errors: Vec<QueryError>,
}

#[utoipa::path(post, operation_id = "validateQuery", path = "/projects/{id}/issues/query/validate", tag = "query",
    params(("id" = Uuid, Path)), request_body = ValidateQueryBody,
    responses((status = 200, body = ValidateQueryOut), (status = 404)), security(("bearer" = [])))]
async fn validate_query(
    State(s): State<AppState>,
    user: AuthUser,
    Path(project_id): Path<Uuid>,
    Json(b): Json<ValidateQueryBody>,
) -> ApiResult<Json<ValidateQueryOut>> {
    let cat = query::catalog_for(&s.db, user.id, project_id).await?;
    let errors = match query::compile(&cat, &b.query) {
        Ok(_) => vec![],
        Err(e) => vec![e],
    };
    Ok(Json(ValidateQueryOut {
        valid: errors.is_empty(),
        errors,
    }))
}

// ---- catalog -------------------------------------------------------------------------------------

#[derive(Serialize, ToSchema)]
pub struct QueryFieldOut {
    /// The name to write in a query (quote it when it has spaces).
    pub name: String,
    /// Other names the field answers to.
    pub aliases: Vec<String>,
    /// `system` or `custom`.
    pub source: String,
    /// What its values are: `project`, `key`, `type`, `status`, `status_category`, `list`,
    /// `space`, `sprint`, `issue`, `datetime`, `user`, `text`, `link_type`, or a custom field type.
    pub r#type: String,
    pub operators: Vec<String>,
    /// Whether `WAS` and `CHANGED` work with it.
    pub history: bool,
    /// Whether ORDER BY works with it.
    pub sortable: bool,
    /// The values to suggest, when there is a closed set of them.
    pub values: Vec<String>,
}

#[derive(Serialize, ToSchema)]
pub struct QueryUserOut {
    pub id: Uuid,
    pub name: String,
    pub email: String,
}

#[derive(Serialize, ToSchema)]
pub struct QueryFunctionOut {
    pub name: String,
    /// What it stands for: `date`, `user`, `sprint` or `issue`.
    pub kind: String,
    /// How to call it, such as `startOfWeek([offset])`.
    pub signature: String,
}

/// A status of a list the caller can see, to show the status of found issues.
#[derive(Serialize, ToSchema)]
pub struct QueryStatusOut {
    pub id: Uuid,
    pub name: String,
    pub color: String,
    pub is_completed: bool,
    /// The first status of its list.
    pub first: bool,
}

/// An issue type, with the slugs of the fields found issues are shown with.
#[derive(Serialize, ToSchema)]
pub struct QueryIssueTypeOut {
    pub id: Uuid,
    pub name: String,
    pub icon: String,
    pub color: String,
    pub title_field: Option<String>,
    pub assignee_field: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct QueryCatalogOut {
    pub fields: Vec<QueryFieldOut>,
    pub statuses: Vec<QueryStatusOut>,
    pub issue_types: Vec<QueryIssueTypeOut>,
    pub users: Vec<QueryUserOut>,
    pub functions: Vec<QueryFunctionOut>,
    pub keywords: Vec<String>,
}

fn ops(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

const SET_OPS: &[&str] = &["=", "!=", "in", "not in", "is", "is not"];
const ORDER_OPS: &[&str] = &[
    "=", "!=", "<", "<=", ">", ">=", "in", "not in", "is", "is not",
];

fn custom_ops(ty: &str, ranked: bool) -> (&'static [&'static str], bool) {
    match ty {
        "text" | "text_area" | "email" | "url" | "stage" => (
            &["=", "!=", "~", "!~", "in", "not in", "is", "is not"],
            true,
        ),
        "rich" => (&["~", "!~", "is", "is not"], false),
        "asset" => (
            &["=", "!=", "~", "!~", "in", "not in", "is", "is not"],
            false,
        ),
        "number" | "percentage" | "currency" | "date" | "date_time" => (ORDER_OPS, true),
        "checkbox" => (&["=", "!=", "is", "is not"], true),
        "dropdown" if ranked => (
            &[
                "=", "!=", "<", "<=", ">", ">=", "~", "!~", "in", "not in", "is", "is not",
            ],
            true,
        ),
        "dropdown" | "label" => (
            &["=", "!=", "~", "!~", "in", "not in", "is", "is not"],
            ty == "dropdown",
        ),
        _ => (SET_OPS, ty == "user"),
    }
}

fn unique(mut v: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    v.retain(|x| seen.insert(x.to_lowercase()));
    v
}

fn catalog_out(cat: &Catalog) -> QueryCatalogOut {
    let mut fields = vec![];
    for (sys, names) in SYSTEM_FIELDS {
        let (ty, operators, history, sortable, values): (&str, &[&str], bool, bool, Vec<String>) =
            match sys {
                Sys::Project => (
                    "project",
                    &["=", "!=", "in", "not in"],
                    false,
                    true,
                    cat.workspaces.iter().map(|w| w.key.clone()).collect(),
                ),
                Sys::Key => ("key", ORDER_OPS, false, true, vec![]),
                Sys::Type => (
                    "type",
                    &["=", "!=", "in", "not in"],
                    false,
                    true,
                    unique(cat.card_types.iter().map(|t| t.name.clone()).collect()),
                ),
                Sys::Status => (
                    "status",
                    SET_OPS,
                    true,
                    true,
                    unique(cat.stages.iter().map(|s| s.name.clone()).collect()),
                ),
                Sys::StatusCategory => (
                    "status_category",
                    SET_OPS,
                    false,
                    true,
                    ops(&["To Do", "In Progress", "Done"]),
                ),
                Sys::List => (
                    "list",
                    SET_OPS,
                    false,
                    false,
                    unique(cat.lists.iter().map(|l| l.name.clone()).collect()),
                ),
                Sys::Space => (
                    "space",
                    SET_OPS,
                    false,
                    false,
                    unique(cat.spaces.iter().map(|s| s.name.clone()).collect()),
                ),
                Sys::Sprint => (
                    "sprint",
                    SET_OPS,
                    true,
                    false,
                    unique(cat.sprints.iter().map(|s| s.name.clone()).collect()),
                ),
                Sys::Component => (
                    "component",
                    SET_OPS,
                    false,
                    false,
                    unique(cat.components.iter().map(|k| k.name.clone()).collect()),
                ),
                Sys::Release => (
                    "release",
                    SET_OPS,
                    true,
                    false,
                    unique(cat.releases.iter().map(|r| r.name.clone()).collect()),
                ),
                Sys::Parent => ("issue", SET_OPS, false, true, vec![]),
                Sys::Created | Sys::Updated => ("datetime", ORDER_OPS, false, true, vec![]),
                Sys::Creator => ("user", SET_OPS, false, true, vec![]),
                Sys::Text | Sys::Comment => ("text", &["~", "!~"], false, false, vec![]),
                Sys::LinkType => (
                    "link_type",
                    SET_OPS,
                    false,
                    false,
                    ops(&[
                        "blocks",
                        "is blocked by",
                        "duplicates",
                        "is duplicated by",
                        "relates to",
                        "clones",
                        "is cloned by",
                    ]),
                ),
            };
        fields.push(QueryFieldOut {
            name: names[0].to_owned(),
            aliases: names[1..].iter().map(|n| n.to_string()).collect(),
            source: "system".into(),
            r#type: ty.into(),
            operators: ops(operators),
            history,
            sortable,
            values,
        });
    }
    // One entry per field name; a field that exists in several card types is one field.
    let mut seen = std::collections::HashSet::new();
    for f in &cat.fields {
        if !seen.insert(f.name.to_lowercase()) {
            continue;
        }
        let ident = Ident {
            name: f.name.clone(),
            span: Span { start: 0, end: 0 },
        };
        // A custom field whose name is also a system field's is reached by its slug.
        let name = match resolve(cat, &ident) {
            Ok(Resolved::Custom(..)) => f.name.clone(),
            _ => f.slug.clone(),
        };
        let ranked = f.ty == "dropdown" && !f.multiple && !f.items.is_empty();
        let (operators, sortable) = custom_ops(&f.ty, ranked);
        fields.push(QueryFieldOut {
            aliases: if name == f.slug {
                vec![]
            } else {
                vec![f.slug.clone()]
            },
            name,
            source: "custom".into(),
            r#type: f.ty.clone(),
            operators: ops(operators),
            history: !matches!(f.ty.as_str(), "rich" | "card" | "asset"),
            sortable: sortable || f.ty == "user",
            values: f.items.clone(),
        });
    }
    let functions = [
        ("currentUser", "user", "currentUser()"),
        ("now", "date", "now()"),
        ("startOfDay", "date", "startOfDay([offset])"),
        ("endOfDay", "date", "endOfDay([offset])"),
        ("startOfWeek", "date", "startOfWeek([offset])"),
        ("endOfWeek", "date", "endOfWeek([offset])"),
        ("startOfMonth", "date", "startOfMonth([offset])"),
        ("endOfMonth", "date", "endOfMonth([offset])"),
        ("startOfYear", "date", "startOfYear([offset])"),
        ("endOfYear", "date", "endOfYear([offset])"),
        ("openSprints", "sprint", "openSprints()"),
        ("closedSprints", "sprint", "closedSprints()"),
        ("releasedReleases", "release", "releasedReleases()"),
        ("unreleasedReleases", "release", "unreleasedReleases()"),
        ("futureSprints", "sprint", "futureSprints()"),
        (
            "linkedIssues",
            "issue",
            "linkedIssues(issueKey[, linkType])",
        ),
        ("aql", "asset", "aql(\"objectType = Server\")"),
    ]
    .into_iter()
    .map(|(name, kind, signature)| QueryFunctionOut {
        name: name.into(),
        kind: kind.into(),
        signature: signature.into(),
    })
    .collect();
    let slug_of = |t: &query::catalog::CardType, pick: fn(&query::catalog::Field) -> bool| {
        cat.fields
            .iter()
            .filter(|f| pick(f))
            .find(|f| {
                f.card_type_id == Some(t.id)
                    || (f.card_type_id.is_none() && f.workspace_id == t.workspace_id)
            })
            .map(|f| f.slug.clone())
    };
    QueryCatalogOut {
        fields,
        statuses: cat
            .stages
            .iter()
            .map(|s| QueryStatusOut {
                id: s.id,
                name: s.name.clone(),
                color: s.color.clone(),
                is_completed: s.is_completed,
                first: s.first,
            })
            .collect(),
        issue_types: cat
            .card_types
            .iter()
            .map(|t| QueryIssueTypeOut {
                id: t.id,
                name: t.name.clone(),
                icon: t.icon.clone(),
                color: t.color.clone(),
                title_field: slug_of(t, |f| f.is_title),
                assignee_field: slug_of(t, |f| f.is_assignee),
            })
            .collect(),
        users: cat
            .users
            .iter()
            .map(|u| QueryUserOut {
                id: u.id,
                name: u.full_name(),
                email: u.email.clone(),
            })
            .collect(),
        functions,
        keywords: ops(&[
            "AND", "OR", "NOT", "IN", "IS", "EMPTY", "ORDER BY", "ASC", "DESC", "WAS", "CHANGED",
            "FROM", "TO", "BY", "AFTER", "BEFORE", "ON", "DURING",
        ]),
    }
}

#[utoipa::path(get, operation_id = "getQueryCatalog", path = "/projects/{id}/issues/query/catalog", tag = "query",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = QueryCatalogOut), (status = 404)), security(("bearer" = [])))]
async fn query_catalog(
    State(s): State<AppState>,
    user: AuthUser,
    Path(project_id): Path<Uuid>,
) -> ApiResult<Json<QueryCatalogOut>> {
    let cat = query::catalog_for(&s.db, user.id, project_id).await?;
    Ok(Json(catalog_out(&cat)))
}

// ---- saved filters -------------------------------------------------------------------------------

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct SavedFilterOut {
    pub id: Uuid,
    pub project_id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub query: String,
    /// Visible to every member of the project, not only to its owner.
    pub shared: bool,
    pub owner_id: Uuid,
    pub owner_name: String,
    /// Whether the caller owns it (and so may change it).
    pub mine: bool,
    /// Whether the caller marked it as a favourite.
    pub favourite: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// `$1` is the caller.
const FILTER_COLS: &str = "f.id, f.project_id, f.name, f.description, f.query, f.shared, f.owner_id,
  (SELECT u.first_name || ' ' || u.last_name FROM users u WHERE u.id = f.owner_id) AS owner_name,
  f.owner_id = $1 AS mine,
  EXISTS (SELECT 1 FROM saved_filter_favourites fv WHERE fv.filter_id = f.id AND fv.user_id = $1) AS favourite,
  f.created_at, f.updated_at";

#[derive(Deserialize, ToSchema)]
pub struct SavedFilterBody {
    pub name: String,
    pub description: Option<String>,
    pub query: String,
    pub shared: Option<bool>,
}

#[derive(Deserialize, ToSchema)]
pub struct SavedFilterPatch {
    pub name: Option<String>,
    /// An empty text removes the description.
    pub description: Option<String>,
    pub query: Option<String>,
    pub shared: Option<bool>,
}

async fn load_filter(s: &AppState, user_id: Uuid, id: Uuid) -> ApiResult<SavedFilterOut> {
    let sql = format!("SELECT {FILTER_COLS} FROM saved_filters f WHERE f.id = $2");
    let f: SavedFilterOut = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(user_id)
        .bind(id)
        .fetch_optional(&s.db)
        .await?
        .ok_or(ApiError::NotFound)?;
    // Someone else's private filter, or a filter of a project the caller is not in, does not exist
    // for them.
    require_membership(&s.db, user_id, f.project_id, Role::Viewer)
        .await
        .map_err(|_| ApiError::NotFound)?;
    if !f.mine && !f.shared {
        return Err(ApiError::NotFound);
    }
    Ok(f)
}

fn check_filter(name: Option<&str>, description: Option<&str>, q: Option<&str>) -> ApiResult<()> {
    if let Some(n) = name {
        short(n, 100, "name")?;
    }
    if description.is_some_and(|d| d.chars().count() > 1000) {
        return Err(bad("description must be at most 1000 characters"));
    }
    if let Some(q) = q {
        if q.trim().is_empty() {
            return Err(bad("the query is empty"));
        }
    }
    Ok(())
}

#[utoipa::path(get, operation_id = "listSavedFilters", path = "/projects/{id}/filters", tag = "query",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = Vec<SavedFilterOut>), (status = 404)), security(("bearer" = [])))]
async fn list_filters(
    State(s): State<AppState>,
    user: AuthUser,
    Path(project_id): Path<Uuid>,
) -> ApiResult<Json<Vec<SavedFilterOut>>> {
    require_membership(&s.db, user.id, project_id, Role::Viewer).await?;
    let sql = format!(
        "SELECT {FILTER_COLS} FROM saved_filters f
          WHERE f.project_id = $2 AND (f.owner_id = $1 OR f.shared)
          ORDER BY lower(f.name), f.created_at LIMIT 500"
    );
    let rows = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(user.id)
        .bind(project_id)
        .fetch_all(&s.db)
        .await?;
    Ok(Json(rows))
}

#[utoipa::path(post, operation_id = "createSavedFilter", path = "/projects/{id}/filters", tag = "query",
    params(("id" = Uuid, Path)), request_body = SavedFilterBody,
    responses((status = 200, body = SavedFilterOut), (status = 400), (status = 404)), security(("bearer" = [])))]
async fn create_filter(
    State(s): State<AppState>,
    user: AuthUser,
    Path(project_id): Path<Uuid>,
    Json(b): Json<SavedFilterBody>,
) -> ApiResult<Json<SavedFilterOut>> {
    check_filter(Some(&b.name), b.description.as_deref(), Some(&b.query))?;
    let cat = query::catalog_for(&s.db, user.id, project_id).await?;
    query::compile(&cat, &b.query)?;
    let (n,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM saved_filters WHERE project_id = $1 AND owner_id = $2",
    )
    .bind(project_id)
    .bind(user.id)
    .fetch_one(&s.db)
    .await?;
    if n >= 200 {
        return Err(bad("you can keep at most 200 filters per project"));
    }
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO saved_filters (id, project_id, owner_id, name, description, query, shared)
         VALUES ($1, $2, $3, $4, NULLIF(btrim($5), ''), $6, $7)",
    )
    .bind(id)
    .bind(project_id)
    .bind(user.id)
    .bind(b.name.trim())
    .bind(b.description.as_deref())
    .bind(b.query.trim())
    .bind(b.shared.unwrap_or(false))
    .execute(&s.db)
    .await?;
    Ok(Json(load_filter(&s, user.id, id).await?))
}

#[utoipa::path(patch, operation_id = "updateSavedFilter", path = "/filters/{id}", tag = "query",
    params(("id" = Uuid, Path)), request_body = SavedFilterPatch,
    responses((status = 200, body = SavedFilterOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn update_filter(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<SavedFilterPatch>,
) -> ApiResult<Json<SavedFilterOut>> {
    let f = load_filter(&s, user.id, id).await?;
    if !f.mine {
        return Err(ApiError::Forbidden);
    }
    check_filter(
        b.name.as_deref(),
        b.description.as_deref(),
        b.query.as_deref(),
    )?;
    if let Some(q) = &b.query {
        let cat = query::catalog_for(&s.db, user.id, f.project_id).await?;
        query::compile(&cat, q)?;
    }
    sqlx::query(
        "UPDATE saved_filters SET name = COALESCE($2, name),
                description = CASE WHEN $3::text IS NULL THEN description ELSE NULLIF(btrim($3), '') END,
                query = COALESCE($4, query), shared = COALESCE($5, shared), updated_at = now()
          WHERE id = $1",
    )
    .bind(id)
    .bind(b.name.as_deref().map(str::trim))
    .bind(b.description.as_deref())
    .bind(b.query.as_deref().map(str::trim))
    .bind(b.shared)
    .execute(&s.db)
    .await?;
    Ok(Json(load_filter(&s, user.id, id).await?))
}

#[utoipa::path(delete, operation_id = "deleteSavedFilter", path = "/filters/{id}", tag = "query",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = OkOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn delete_filter(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    let f = load_filter(&s, user.id, id).await?;
    // Project admins can tidy up shared filters of others.
    if !f.mine {
        let (role, _) = require_membership(&s.db, user.id, f.project_id, Role::Viewer).await?;
        if role < Role::Admin {
            return Err(ApiError::Forbidden);
        }
    }
    sqlx::query("DELETE FROM saved_filters WHERE id = $1")
        .bind(id)
        .execute(&s.db)
        .await?;
    Ok(Json(OkOut { ok: true }))
}

#[utoipa::path(put, operation_id = "favouriteSavedFilter", path = "/filters/{id}/favourite", tag = "query",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = SavedFilterOut), (status = 404)), security(("bearer" = [])))]
async fn favourite_filter(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<SavedFilterOut>> {
    load_filter(&s, user.id, id).await?;
    sqlx::query(
        "INSERT INTO saved_filter_favourites (filter_id, user_id) VALUES ($1, $2) ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(user.id)
    .execute(&s.db)
    .await?;
    Ok(Json(load_filter(&s, user.id, id).await?))
}

#[utoipa::path(delete, operation_id = "unfavouriteSavedFilter", path = "/filters/{id}/favourite", tag = "query",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = SavedFilterOut), (status = 404)), security(("bearer" = [])))]
async fn unfavourite_filter(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<SavedFilterOut>> {
    load_filter(&s, user.id, id).await?;
    sqlx::query("DELETE FROM saved_filter_favourites WHERE filter_id = $1 AND user_id = $2")
        .bind(id)
        .bind(user.id)
        .execute(&s.db)
        .await?;
    Ok(Json(load_filter(&s, user.id, id).await?))
}
