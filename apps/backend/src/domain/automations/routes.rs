//! HTTP side of automations: the catalog the UI offers, create/edit/delete, runs, and webhooks.

use axum::{
    extract::{Path, State},
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::types::Json as SqlJson;
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use crate::{
    error::{ApiError, ApiResult},
    routes::OkOut,
    security::auth::AuthUser,
    security::authz::{require_workspace_role, Role},
    state::AppState,
};

use super::engine::{finish_run, signing_key, start_run, RunInput};
use super::{bad, ACTIONS, TRIGGERS};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(automation_catalog))
        .routes(routes!(list_automations, create_automation))
        .routes(routes!(
            get_automation,
            update_automation,
            delete_automation
        ))
        .routes(routes!(list_runs))
        .routes(routes!(run_manually))
        .routes(routes!(manual_rules_for_card))
        .routes(routes!(regenerate_webhook_token))
        .routes(routes!(get_signing_secret))
        .routes(routes!(incoming_webhook))
}

// ---- catalog (what the UI offers) -----------------------------------------------------------

#[derive(Serialize, ToSchema)]
pub struct HandlerInfo {
    pub value: String,
    pub title: String,
    pub description: String,
    /// JSON keys the step expects in `config`.
    pub config_keys: Vec<String>,
}

#[derive(Serialize, ToSchema)]
pub struct Catalog {
    pub triggers: Vec<HandlerInfo>,
    pub actions: Vec<HandlerInfo>,
}

#[utoipa::path(get, operation_id = "getAutomationCatalog", path = "/automations/catalog", tag = "automations",
    responses((status = 200, body = Catalog)), security(("bearer" = [])))]
async fn automation_catalog(_user: AuthUser) -> Json<Catalog> {
    let h = |v: &str, t: &str, d: &str, k: &[&str]| HandlerInfo {
        value: v.into(),
        title: t.into(),
        description: d.into(),
        config_keys: k.iter().map(|s| s.to_string()).collect(),
    };
    Json(Catalog {
        triggers: vec![
            h(
                "card_created",
                "Card created",
                "A card is created in a list.",
                &[],
            ),
            h(
                "field_updated",
                "Field updated",
                "A field changes. Optional `field` (slug), `from`, `to`.",
                &["field", "from", "to"],
            ),
            h(
                "stage_changed",
                "Stage changed",
                "A card moves to another stage. Optional `from`, `to` (stage ids).",
                &["from", "to"],
            ),
            h(
                "comment_created",
                "Comment created",
                "A comment is added to a card. Like every event trigger it ignores what other rules did, unless `trigger_config.allow_rule_trigger` is true.",
                &[],
            ),
            h(
                "comment_updated",
                "Comment edited",
                "A comment on a card is edited.",
                &[],
            ),
            h(
                "comment_deleted",
                "Comment deleted",
                "A comment on a card is deleted. `{{trigger.comment.text}}` is what it said.",
                &[],
            ),
            h(
                "card_deleted",
                "Card deleted",
                "A card is deleted (its sub-cards with it).",
                &[],
            ),
            h(
                "attachment_added",
                "File attached",
                "A file is attached to a card. `{{trigger.file.name}}` names it.",
                &[],
            ),
            h(
                "attachment_removed",
                "File removed",
                "A file is taken off a card. `{{trigger.file.name}}` names it.",
                &[],
            ),
            h(
                "assignee_added",
                "Assignee added",
                "Someone is assigned. Optional `user_id`.",
                &["user_id"],
            ),
            h(
                "assignee_removed",
                "Assignee removed",
                "Someone is unassigned. Optional `user_id`.",
                &["user_id"],
            ),
            h(
                "manual",
                "Manual trigger",
                "A person starts the rule on an issue with the Run rule button.",
                &[],
            ),
            h(
                "scheduled",
                "Scheduled",
                "On a timetable (UTC): `every` hour, day, week or month, at `at` (08:00), on `weekday` (0 = Monday) or `day` (1-28). With `stage_id` the rule runs for every issue in that status.",
                &["every", "at", "weekday", "day", "stage_id"],
            ),
            h(
                "date_arrives",
                "Date arrives",
                "A date field of a card (`field`, default `due_at`) is reached. `offset_minutes` shifts the moment (negative = before). Date-only values count as 00:00 UTC.",
                &["field", "offset_minutes"],
            ),
        ],
        actions: vec![
            h(
                "condition",
                "Condition",
                "Go on only if `field` (a slug, or `stage`) `operator` (equals, not_equals, contains, not_contains, is_empty, is_not_empty, greater, less, one_of, not_one_of) `value`; otherwise the rule stops here. `field` may also be `$type` (issue type id) or `$initiator` (user id). Conditions in a row must all hold; with `match: any` on the first, one of them.",
                &["field", "operator", "value", "match"],
            ),
            h(
                "else_branch",
                "Otherwise",
                "Splits the rule: when a condition before it fails, the steps after it run; when it passes, the rule ends here. Followed by conditions it is an \"else if\".",
                &[],
            ),
            h(
                "clone_card",
                "Clone the issue",
                "Creates a copy of the issue in its board and status and links it as `clones`. `prefix` goes before the summary.",
                &["prefix"],
            ),
            h(
                "link_issues",
                "Link issues",
                "Links the issue to `issue_key` (such as WORK-12) with `link_type`: blocks, duplicates, relates or clones.",
                &["link_type", "issue_key"],
            ),
            h(
                "delete_issue",
                "Delete the issue",
                "Deletes the issue with its sub-issues. Nothing after it in the same branch can work on it.",
                &[],
            ),
            h(
                "manage_watchers",
                "Manage watchers",
                "`add` / `remove` lists of user ids, or `$reporter` / `$assignee` / `$initiator`.",
                &["add", "remove"],
            ),
            h(
                "log_work",
                "Log work",
                "Books `minutes` on the issue with an optional `comment`, in the name of the rule's owner.",
                &["minutes", "comment"],
            ),
            h(
                "log_action",
                "Log action",
                "Writes `message` into the log of the run.",
                &["message"],
            ),
            h(
                "set_field",
                "Set a field",
                "Set `field` (slug) to `value`. `mode` add or remove changes a list field instead of replacing it.",
                &["field", "value", "mode"],
            ),
            h(
                "set_stage",
                "Set stage",
                "Move the card to `stage_id`.",
                &["stage_id"],
            ),
            h(
                "change_assignee",
                "Change assignee",
                "`add` / `remove` lists of user ids, or `$reporter` / `$initiator`. `clear` true unassigns first.",
                &["add", "remove", "clear"],
            ),
            h(
                "create_comment",
                "Create a comment",
                "Adds `content` as a comment.",
                &["content"],
            ),
            h(
                "create_card",
                "Create a card",
                "Create in `list_id` with `data` and optional `stage_id` and `card_type_id`.",
                &["list_id", "stage_id", "card_type_id", "data"],
            ),
            h(
                "create_sub_card",
                "Create a sub card",
                "Create a child card with `data`.",
                &["data", "stage_id"],
            ),
        ],
    })
}

// ---- model ----------------------------------------------------------------------------------

#[derive(Serialize, Deserialize, ToSchema, Clone)]
pub struct StepIo {
    /// One of the action types from the catalog.
    pub action_type: String,
    #[schema(value_type = Object)]
    pub config: Value,
}

#[derive(Serialize, Deserialize, ToSchema, Clone)]
pub struct LocationIo {
    /// `space` or `list`
    pub location_type: String,
    pub location_id: Uuid,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct AutomationRow {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub name: String,
    pub is_enabled: bool,
    pub trigger_type: String,
    #[schema(value_type = Object)]
    pub trigger_config: SqlJson<Value>,
    pub created_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// A webhook URL exists for this automation (trigger type `webhook`).
    pub has_webhook: bool,
}

#[derive(Serialize, ToSchema)]
pub struct AutomationOut {
    #[serde(flatten)]
    pub automation: AutomationRow,
    pub steps: Vec<StepIo>,
    pub locations: Vec<LocationIo>,
}

const COLS: &str = "id, workspace_id, name, is_enabled, trigger_type, trigger_config, created_by, created_at, updated_at, webhook_token_hash IS NOT NULL AS has_webhook";

async fn load(s: &AppState, id: Uuid) -> ApiResult<AutomationOut> {
    let sql = format!("SELECT {COLS} FROM automations WHERE id = $1 AND deleted_at IS NULL");
    let automation: AutomationRow = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(&s.db)
        .await?
        .ok_or(ApiError::NotFound)?;
    let steps: Vec<(String, SqlJson<Value>)> = sqlx::query_as("SELECT action_type, config FROM automation_steps WHERE automation_id = $1 ORDER BY sort_order").bind(id).fetch_all(&s.db).await?;
    let locations: Vec<(String, Uuid)> = sqlx::query_as(
        "SELECT location_type, location_id FROM automation_locations WHERE automation_id = $1",
    )
    .bind(id)
    .fetch_all(&s.db)
    .await?;
    Ok(AutomationOut {
        automation,
        steps: steps
            .into_iter()
            .map(|(a, c)| StepIo {
                action_type: a,
                config: c.0,
            })
            .collect(),
        locations: locations
            .into_iter()
            .map(|(t, i)| LocationIo {
                location_type: t,
                location_id: i,
            })
            .collect(),
    })
}

fn check_def(
    name: Option<&str>,
    trigger: Option<&str>,
    trigger_config: &Option<Value>,
    steps: &Option<Vec<StepIo>>,
    allow_http: bool,
) -> ApiResult<()> {
    if let Some(n) = name {
        if n.trim().is_empty() || n.chars().count() > 100 {
            return Err(bad("name must be 1-100 characters"));
        }
    }
    if let Some(t) = trigger {
        if !TRIGGERS.contains(&t) {
            return Err(bad("unknown trigger type"));
        }
    }
    if let Some(c) = trigger_config {
        if !c.is_object() || c.to_string().len() > 8192 {
            return Err(bad("trigger_config must be a small object"));
        }
        if trigger == Some("date_arrives") {
            crate::services::scheduler::DateConfig::parse(c).map_err(bad)?;
        }
        if trigger == Some("scheduled") {
            crate::services::scheduler::ScheduleConfig::parse(c).map_err(bad)?;
        }
    }
    if let Some(steps) = steps {
        if steps.is_empty() || steps.len() > 20 {
            return Err(bad("1-20 steps required"));
        }
        for st in steps {
            if !ACTIONS.contains(&st.action_type.as_str()) {
                return Err(bad("unknown action type"));
            }
            if !st.config.is_object() || st.config.to_string().len() > 64 * 1024 {
                return Err(bad("step config must be an object under 64 KB"));
            }
            if st.action_type == "condition" {
                let ops = [
                    "equals",
                    "not_equals",
                    "contains",
                    "not_contains",
                    "is_empty",
                    "is_not_empty",
                    "greater",
                    "less",
                    "one_of",
                    "not_one_of",
                ];
                let field_ok = st
                    .config
                    .get("field")
                    .and_then(Value::as_str)
                    .is_some_and(|f| !f.is_empty());
                let op_ok = st
                    .config
                    .get("operator")
                    .and_then(Value::as_str)
                    .is_some_and(|o| ops.contains(&o));
                if !field_ok || !op_ok {
                    return Err(bad("a condition needs a `field` and a known `operator`"));
                }
            }
            if st.action_type == "link_issues" {
                let ok = st
                    .config
                    .get("issue_key")
                    .and_then(Value::as_str)
                    .is_some_and(|k| k.contains('-'))
                    && st
                        .config
                        .get("link_type")
                        .and_then(Value::as_str)
                        .is_none_or(|t| ["blocks", "duplicates", "relates", "clones"].contains(&t));
                if !ok {
                    return Err(bad(
                        "link_issues needs an `issue_key` like WORK-12 and a known `link_type`",
                    ));
                }
            }
            if st.action_type == "log_work"
                && !st
                    .config
                    .get("minutes")
                    .and_then(Value::as_i64)
                    .is_some_and(|m| (1..=10080).contains(&m))
            {
                return Err(bad("log_work needs `minutes` between 1 and 10080"));
            }
            if st.action_type == "log_action"
                && st
                    .config
                    .get("message")
                    .and_then(Value::as_str)
                    .is_none_or(str::is_empty)
            {
                return Err(bad("log_action needs a `message`"));
            }
            if st.action_type == "send_webhook" {
                let url = st
                    .config
                    .get("url")
                    .and_then(Value::as_str)
                    .ok_or_else(|| bad("send_webhook needs a `url`"))?;
                crate::security::ssrf::validate_url(url, allow_http)
                    .map_err(|e| bad(e.to_string()))?;
                if let Some(m) = st.config.get("method").and_then(Value::as_str) {
                    if !["GET", "POST", "PUT", "PATCH", "DELETE"]
                        .contains(&m.to_ascii_uppercase().as_str())
                    {
                        return Err(bad(
                            "send_webhook `method` must be GET, POST, PUT, PATCH or DELETE",
                        ));
                    }
                }
                if let Some(m) = st.config.get("mode").and_then(Value::as_str) {
                    if !["issue", "automation", "custom"].contains(&m) {
                        return Err(bad(
                            "send_webhook `mode` must be issue, automation or custom",
                        ));
                    }
                }
            }
            if st.action_type == "send_email"
                && st
                    .config
                    .get("to")
                    .and_then(Value::as_str)
                    .is_none_or(|t| t.trim().is_empty())
            {
                return Err(bad("send_email needs a recipient (`to`)"));
            }
        }
    }
    Ok(())
}

async fn check_locations(s: &AppState, workspace_id: Uuid, locs: &[LocationIo]) -> ApiResult<()> {
    for l in locs {
        let sql = match l.location_type.as_str() {
            "space" => "SELECT count(*) FROM spaces WHERE id = $1 AND workspace_id = $2 AND deleted_at IS NULL",
            "list" => "SELECT count(*) FROM lists WHERE id = $1 AND workspace_id = $2 AND deleted_at IS NULL",
            _ => return Err(bad("location_type must be space or list")),
        };
        let n: (i64,) = sqlx::query_as(sql)
            .bind(l.location_id)
            .bind(workspace_id)
            .fetch_one(&s.db)
            .await?;
        if n.0 == 0 {
            return Err(bad("location not found in this workspace"));
        }
    }
    Ok(())
}

#[utoipa::path(get, operation_id = "listAutomations", path = "/workspaces/{id}/automations", tag = "automations",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<AutomationOut>), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn list_automations(
    State(s): State<AppState>,
    user: AuthUser,
    Path(wid): Path<Uuid>,
) -> ApiResult<Json<Vec<AutomationOut>>> {
    require_workspace_role(&s.db, user.id, wid, Role::Admin).await?;
    let ids: Vec<(Uuid,)> = sqlx::query_as("SELECT id FROM automations WHERE workspace_id = $1 AND deleted_at IS NULL ORDER BY created_at").bind(wid).fetch_all(&s.db).await?;
    let mut out = vec![];
    for (id,) in ids {
        out.push(load(&s, id).await?);
    }
    Ok(Json(out))
}

#[derive(Deserialize, ToSchema)]
pub struct AutomationBody {
    pub name: String,
    pub trigger_type: String,
    #[schema(value_type = Option<Object>)]
    pub trigger_config: Option<Value>,
    pub steps: Vec<StepIo>,
    pub locations: Option<Vec<LocationIo>>,
    pub is_enabled: Option<bool>,
}

async fn write_children(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    id: Uuid,
    steps: &[StepIo],
    locations: &[LocationIo],
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM automation_steps WHERE automation_id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await?;
    for (i, st) in steps.iter().enumerate() {
        sqlx::query("INSERT INTO automation_steps (id, automation_id, sort_order, action_type, config) VALUES ($1,$2,$3,$4,$5)")
            .bind(Uuid::new_v4()).bind(id).bind(i as i32).bind(&st.action_type).bind(SqlJson(&st.config)).execute(&mut **tx).await?;
    }
    sqlx::query("DELETE FROM automation_locations WHERE automation_id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await?;
    for l in locations {
        sqlx::query("INSERT INTO automation_locations (automation_id, location_type, location_id) VALUES ($1,$2,$3) ON CONFLICT DO NOTHING")
            .bind(id).bind(&l.location_type).bind(l.location_id).execute(&mut **tx).await?;
    }
    Ok(())
}

#[utoipa::path(post, operation_id = "createAutomation", path = "/workspaces/{id}/automations", tag = "automations",
    params(("id" = Uuid, Path)), request_body = AutomationBody,
    responses((status = 200, body = AutomationOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn create_automation(
    State(s): State<AppState>,
    user: AuthUser,
    Path(wid): Path<Uuid>,
    Json(b): Json<AutomationBody>,
) -> ApiResult<Json<AutomationOut>> {
    require_workspace_role(&s.db, user.id, wid, Role::Admin).await?;
    check_def(
        Some(&b.name),
        Some(&b.trigger_type),
        &b.trigger_config,
        &Some(b.steps.clone()),
        s.config.webhook_allow_http,
    )?;
    let locs = b.locations.clone().unwrap_or_default();
    check_locations(&s, wid, &locs).await?;
    let id = Uuid::new_v4();
    let mut tx = s.db.begin().await?;
    sqlx::query("INSERT INTO automations (id, workspace_id, name, is_enabled, trigger_type, trigger_config, created_by) VALUES ($1,$2,$3,$4,$5,$6,$7)")
        .bind(id).bind(wid).bind(b.name.trim()).bind(b.is_enabled.unwrap_or(false)).bind(&b.trigger_type)
        .bind(SqlJson(b.trigger_config.unwrap_or_else(|| json!({})))).bind(user.id).execute(&mut *tx).await?;
    write_children(&mut tx, id, &b.steps, &locs).await?;
    tx.commit().await?;
    Ok(Json(load(&s, id).await?))
}

async fn authorize(s: &AppState, user: &AuthUser, id: Uuid) -> ApiResult<Uuid> {
    let row: Option<(Uuid,)> =
        sqlx::query_as("SELECT workspace_id FROM automations WHERE id = $1 AND deleted_at IS NULL")
            .bind(id)
            .fetch_optional(&s.db)
            .await?;
    let (wid,) = row.ok_or(ApiError::NotFound)?;
    require_workspace_role(&s.db, user.id, wid, Role::Admin).await?;
    Ok(wid)
}

#[utoipa::path(get, operation_id = "getAutomation", path = "/automations/{id}", tag = "automations",
    params(("id" = Uuid, Path)), responses((status = 200, body = AutomationOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn get_automation(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<AutomationOut>> {
    authorize(&s, &user, id).await?;
    Ok(Json(load(&s, id).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct AutomationPatch {
    pub name: Option<String>,
    pub is_enabled: Option<bool>,
    pub trigger_type: Option<String>,
    #[schema(value_type = Option<Object>)]
    pub trigger_config: Option<Value>,
    pub steps: Option<Vec<StepIo>>,
    pub locations: Option<Vec<LocationIo>>,
}

#[utoipa::path(patch, operation_id = "updateAutomation", path = "/automations/{id}", tag = "automations",
    params(("id" = Uuid, Path)), request_body = AutomationPatch,
    responses((status = 200, body = AutomationOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn update_automation(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<AutomationPatch>,
) -> ApiResult<Json<AutomationOut>> {
    let wid = authorize(&s, &user, id).await?;
    check_def(
        b.name.as_deref(),
        b.trigger_type.as_deref(),
        &b.trigger_config,
        &b.steps,
        s.config.webhook_allow_http,
    )?;
    if let Some(l) = &b.locations {
        check_locations(&s, wid, l).await?;
    }
    let mut tx = s.db.begin().await?;
    // Whoever last edits an automation becomes the identity it runs as (and is accountable for).
    sqlx::query("UPDATE automations SET name = COALESCE($2,name), is_enabled = COALESCE($3,is_enabled), trigger_type = COALESCE($4,trigger_type), trigger_config = COALESCE($5,trigger_config), created_by = $6, updated_at = now() WHERE id = $1")
        .bind(id).bind(b.name.as_deref().map(str::trim)).bind(b.is_enabled).bind(&b.trigger_type).bind(b.trigger_config.map(SqlJson)).bind(user.id).execute(&mut *tx).await?;
    if b.steps.is_some() || b.locations.is_some() {
        let current = load(&s, id).await?;
        let steps = b.steps.unwrap_or(current.steps);
        let locs = b.locations.unwrap_or(current.locations);
        write_children(&mut tx, id, &steps, &locs).await?;
    }
    tx.commit().await?;
    Ok(Json(load(&s, id).await?))
}

#[utoipa::path(delete, operation_id = "deleteAutomation", path = "/automations/{id}", tag = "automations",
    params(("id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn delete_automation(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    authorize(&s, &user, id).await?;
    sqlx::query("UPDATE automations SET deleted_at = now(), is_enabled = false WHERE id = $1")
        .bind(id)
        .execute(&s.db)
        .await?;
    Ok(Json(OkOut { ok: true }))
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct RunOut {
    pub id: Uuid,
    pub card_id: Option<Uuid>,
    pub status: String,
    pub error: Option<String>,
    /// What `log_action` steps wrote.
    pub log: Option<String>,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
}

#[utoipa::path(get, operation_id = "listAutomationRuns", path = "/automations/{id}/runs", tag = "automations",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<RunOut>), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn list_runs(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<RunOut>>> {
    authorize(&s, &user, id).await?;
    Ok(Json(sqlx::query_as("SELECT id, card_id, status, error, log, started_at, finished_at FROM automation_runs WHERE automation_id = $1 ORDER BY started_at DESC LIMIT 50").bind(id).fetch_all(&s.db).await?))
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct ManualRule {
    pub id: Uuid,
    pub name: String,
}

/// The enabled rules with the `manual` trigger that apply to this issue: what the Run rule menu of
/// the issue offers. Any member of the project may ask.
#[utoipa::path(get, operation_id = "listManualRules", path = "/cards/{id}/manual-rules", tag = "automations",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<ManualRule>), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn manual_rules_for_card(
    State(s): State<AppState>,
    user: AuthUser,
    Path(card): Path<Uuid>,
) -> ApiResult<Json<Vec<ManualRule>>> {
    let ws: Option<(Uuid,)> =
        sqlx::query_as("SELECT workspace_id FROM cards WHERE id = $1 AND deleted_at IS NULL")
            .bind(card)
            .fetch_optional(&s.db)
            .await?;
    let (workspace_id,) = ws.ok_or(ApiError::NotFound)?;
    require_workspace_role(&s.db, user.id, workspace_id, Role::Member).await?;
    let rules: Vec<ManualRule> = sqlx::query_as(
        "SELECT id, name FROM automations
         WHERE workspace_id = $1 AND is_enabled AND deleted_at IS NULL AND trigger_type = 'manual'
         ORDER BY name",
    )
    .bind(workspace_id)
    .fetch_all(&s.db)
    .await?;
    let mut out = Vec::new();
    for r in rules {
        if super::engine::card_in_scope(&s, r.id, card).await? {
            out.push(r);
        }
    }
    Ok(Json(out))
}

#[derive(Deserialize, ToSchema)]
pub struct ManualRunBody {
    /// The issue to run the rule on.
    pub card_id: Uuid,
}

/// Starts a rule with the `manual` trigger on one issue. Any member of the project may do it; the
/// rule still acts with its owner's rights, and only on issues in its scope.
#[utoipa::path(post, operation_id = "runAutomationManually", path = "/automations/{id}/run", tag = "automations",
    params(("id" = Uuid, Path)), request_body = ManualRunBody,
    responses((status = 202, body = HookAccepted), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn run_manually(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<ManualRunBody>,
) -> ApiResult<(axum::http::StatusCode, Json<HookAccepted>)> {
    let row: Option<(Uuid, Option<Uuid>)> = sqlx::query_as(
        "SELECT workspace_id, created_by FROM automations
         WHERE id = $1 AND is_enabled AND deleted_at IS NULL AND trigger_type = 'manual'",
    )
    .bind(id)
    .fetch_optional(&s.db)
    .await?;
    let (workspace_id, creator) = row.ok_or(ApiError::NotFound)?;
    require_workspace_role(&s.db, user.id, workspace_id, Role::Member).await?;
    let in_ws: Option<(Uuid,)> = sqlx::query_as(
        "SELECT id FROM cards WHERE id = $1 AND workspace_id = $2 AND deleted_at IS NULL",
    )
    .bind(b.card_id)
    .bind(workspace_id)
    .fetch_optional(&s.db)
    .await?;
    if in_ws.is_none() || !super::engine::card_in_scope(&s, id, b.card_id).await? {
        return Err(bad("this rule does not apply to that issue"));
    }
    let input = RunInput {
        automation: id,
        creator,
        card_id: Some(b.card_id),
        workspace_id,
        trigger: json!({"type": "manual", "actorId": user.id}),
        depth: 0,
    };
    let run_id = start_run(&s, &input).await?;
    let st = s.clone();
    tokio::spawn(async move {
        if let Err(e) = finish_run(&st, run_id, &input).await {
            tracing::warn!(error = %e, "manual automation failed");
        }
    });
    Ok((
        axum::http::StatusCode::ACCEPTED,
        Json(HookAccepted { run_id }),
    ))
}

// ---- webhooks -------------------------------------------------------------------------------

#[derive(Serialize, ToSchema)]
pub struct WebhookTokenOut {
    /// Path to POST to, relative to the site origin. It contains the secret and is shown only once.
    pub path: String,
}

/// Creates (or rotates) the secret URL of an automation with the `webhook` trigger. The previous
/// URL stops working immediately. Only a hash of the secret is stored.
#[utoipa::path(post, operation_id = "regenerateWebhookToken", path = "/automations/{id}/webhook-token", tag = "automations",
    params(("id" = Uuid, Path)), responses((status = 200, body = WebhookTokenOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn regenerate_webhook_token(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<WebhookTokenOut>> {
    user.require_session()?;
    authorize(&s, &user, id).await?;
    let (ty,): (String,) = sqlx::query_as("SELECT trigger_type FROM automations WHERE id = $1")
        .bind(id)
        .fetch_one(&s.db)
        .await?;
    if ty != "webhook" {
        return Err(bad(
            "only automations with the `webhook` trigger have a webhook URL",
        ));
    }
    let token = crate::security::auth::random_token();
    sqlx::query("UPDATE automations SET webhook_token_hash = $2 WHERE id = $1")
        .bind(id)
        .bind(crate::security::auth::hash_token(&token))
        .execute(&s.db)
        .await?;
    Ok(Json(WebhookTokenOut {
        path: format!("/api/v1/hooks/{id}/{token}"),
    }))
}

#[derive(Serialize, ToSchema)]
pub struct SigningSecretOut {
    /// Hex key. Outbound webhooks carry `X-Work-Signature: sha256=HMAC_SHA256(key, raw body)`.
    pub secret: String,
}

#[utoipa::path(get, operation_id = "getSigningSecret", path = "/automations/{id}/signing-secret", tag = "automations",
    params(("id" = Uuid, Path)), responses((status = 200, body = SigningSecretOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn get_signing_secret(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<SigningSecretOut>> {
    user.require_session()?;
    authorize(&s, &user, id).await?;
    Ok(Json(SigningSecretOut {
        secret: hex::encode(signing_key(&s.config.jwt_secret, id)),
    }))
}

#[derive(Serialize, ToSchema)]
pub struct HookAccepted {
    pub run_id: Uuid,
}

/// Public endpoint: the secret in the URL is the credential. Unknown id, wrong secret, disabled and
/// deleted automations all look the same (404). The run happens in the background.
#[utoipa::path(post, operation_id = "incomingWebhook", path = "/hooks/{id}/{token}", tag = "automations",
    params(("id" = Uuid, Path), ("token" = String, Path)),
    request_body(content = serde_json::Value, description = "Any JSON object. Available as {{trigger.body.*}}; include `card_id` to act on an issue."),
    responses((status = 202, body = HookAccepted), (status = 404), (status = 429)))]
async fn incoming_webhook(
    State(s): State<AppState>,
    axum::extract::ConnectInfo(peer): axum::extract::ConnectInfo<std::net::SocketAddr>,
    headers: axum::http::HeaderMap,
    Path((id, token)): Path<(Uuid, String)>,
    body: axum::body::Bytes,
) -> ApiResult<(axum::http::StatusCode, Json<HookAccepted>)> {
    let ip = crate::security::client_ip::client_ip(&s.config, &headers, peer);
    if !s.hook_limiter.check(&format!("ip:{ip}")).await
        || !s.hook_limiter.check(&format!("automation:{id}")).await
    {
        return Err(ApiError::TooManyRequests);
    }
    if token.len() > 100 || body.len() > 64 * 1024 {
        return Err(ApiError::NotFound);
    }
    let row: Option<(Uuid, Option<Uuid>, Vec<u8>)> = sqlx::query_as(
        "SELECT workspace_id, created_by, webhook_token_hash FROM automations
         WHERE id = $1 AND is_enabled AND deleted_at IS NULL AND trigger_type = 'webhook' AND webhook_token_hash IS NOT NULL",
    )
    .bind(id)
    .fetch_optional(&s.db)
    .await?;
    let (workspace_id, creator, stored) = row.ok_or(ApiError::NotFound)?;
    use subtle::ConstantTimeEq;
    if !bool::from(stored.ct_eq(&crate::security::auth::hash_token(&token))) {
        return Err(ApiError::NotFound);
    }
    let payload: Value = if body.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&body).map_err(|_| bad("body must be JSON"))?
    };
    // An optional `card_id` selects the issue to act on; it must live in the automation's workspace.
    let card_id = match payload.get("card_id").and_then(Value::as_str) {
        Some(c) => {
            let c = Uuid::parse_str(c).map_err(|_| bad("card_id must be a uuid"))?;
            let ok: Option<(Uuid,)> = sqlx::query_as(
                "SELECT id FROM cards WHERE id = $1 AND workspace_id = $2 AND deleted_at IS NULL",
            )
            .bind(c)
            .bind(workspace_id)
            .fetch_optional(&s.db)
            .await?;
            Some(ok.ok_or_else(|| bad("card not found in this workspace"))?.0)
        }
        None => None,
    };
    let input = RunInput {
        automation: id,
        creator,
        card_id,
        workspace_id,
        trigger: json!({"type": "webhook", "body": payload}),
        depth: 0,
    };
    // The run row exists before we answer, so the caller can look the run up by this id.
    let run_id = start_run(&s, &input).await?;
    let st = s.clone();
    tokio::spawn(async move {
        if let Err(e) = finish_run(&st, run_id, &input).await {
            tracing::warn!(error = %e, "webhook automation failed");
        }
    });
    Ok((
        axum::http::StatusCode::ACCEPTED,
        Json(HookAccepted { run_id }),
    ))
}
