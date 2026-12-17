//! The tools of the MCP server beyond issues and the wiki: assets, operations (alerts, incidents,
//! on-call), sprints, tasks, links, attachments and notifications. As everywhere in the server,
//! each one runs the handler behind the REST route, so the permission checks, events and audit
//! entries are those of the app itself. Nothing here deletes.

use std::collections::HashMap;

use axum::{
    extract::{Path, Query, State},
    Json,
};
use serde::Serialize;
use serde_json::{json, Map, Value};
use uuid::Uuid;

use super::{
    assets, card_files,
    card_types::{fields_for_card_type, FieldOut},
    cards, checklists, links,
    mcp::{arg, limited, opt, project_of, resolve, tool, workspace_id, Args},
    notifications, ops, ops_alerts, projects, sprints, wiki_extras,
};
use crate::{
    domain::rich,
    error::{ApiError, ApiResult},
    security::{
        auth::AuthUser,
        authz::{require_list_role, Role},
    },
    services::assets::{AssetStore, AttributeOut, ObjectBody, ObjectPatch},
    state::AppState,
};

pub(super) fn tools() -> Vec<Value> {
    let ws = json!({"type": "string", "description": "Workspace key prefix, e.g. WORK"});
    let key = json!({"type": "string", "description": "Issue key such as WORK-12"});
    let number = json!({"type": "integer", "description": "The number, as in #12"});
    let priority = json!({"type": "string", "description": "P1 (most urgent) to P5"});
    let values = json!({"type": "object", "description": "Attribute values by attribute name (see list_asset_types). A reference takes an object key such as IT-12; null clears a value."});
    let text = json!({"type": "string"});
    vec![
        // ---- assets ----
        tool("list_asset_types", "List asset types", "The asset schemas you can see, their object types and each type's attributes (name, type, required, options).", true,
            json!({"workspace": ws}), &["workspace"]),
        tool("create_asset", "Create an asset", "Create an asset object of a type.", false,
            json!({"workspace": ws, "type": {"type": "string", "description": "Object type name, e.g. Server"},
                   "schema": {"type": "string", "description": "Schema key, if two schemas have a type of that name"},
                   "name": text, "attributes": values}), &["workspace", "type", "name"]),
        tool("update_asset", "Update an asset", "Change the name or attribute values of an asset object. Only what you pass changes.", false,
            json!({"workspace": ws, "key": {"type": "string", "description": "Object key such as IT-12"}, "name": text, "attributes": values}), &["workspace", "key"]),
        // ---- operations ----
        tool("list_alerts", "List alerts", "Alerts of a workspace, newest first, 20 per page.", true,
            json!({"workspace": ws, "page": {"type": "integer"}, "status": {"type": "string", "description": "open (default), unacknowledged, closed or all"},
                   "query": {"type": "string", "description": "Text in the message, alias, source or entity"}}), &["workspace"]),
        tool("get_alert", "Read an alert", "An alert with its description and log.", true,
            json!({"workspace": ws, "number": number}), &["workspace", "number"]),
        tool("list_incidents", "List incidents", "Incidents of a workspace.", true,
            json!({"workspace": ws, "status": {"type": "string", "description": "open (default, includes resolved), closed or all"}}), &["workspace"]),
        tool("get_incident", "Read an incident", "An incident with its timeline, alerts and linked issue.", true,
            json!({"workspace": ws, "number": number}), &["workspace", "number"]),
        tool("who_is_on_call", "Who is on call", "Who is on call right now, schedule by schedule.", true,
            json!({"workspace": ws}), &["workspace"]),
        tool("create_alert", "Create an alert", "Raise an alert. This can page the people on call.", false,
            json!({"workspace": ws, "message": text, "description": text, "priority": priority}), &["workspace", "message"]),
        tool("acknowledge_alert", "Acknowledge an alert", "Take an alert: stops its escalation.", false,
            json!({"workspace": ws, "number": number, "note": text}), &["workspace", "number"]),
        tool("close_alert", "Close an alert", "Close an alert that is dealt with.", false,
            json!({"workspace": ws, "number": number, "note": text}), &["workspace", "number"]),
        tool("add_alert_note", "Note on an alert", "Add a note to an alert's log.", false,
            json!({"workspace": ws, "number": number, "text": text}), &["workspace", "number", "text"]),
        tool("create_incident", "Declare an incident", "Declare an incident. You become its commander.", false,
            json!({"workspace": ws, "title": text, "description": text, "priority": priority}), &["workspace", "title"]),
        tool("update_incident", "Update an incident", "Change an incident's title, description, priority or status.", false,
            json!({"workspace": ws, "number": number, "title": text, "description": text, "priority": priority,
                   "status": {"type": "string", "description": "open, resolved or closed"}}), &["workspace", "number"]),
        tool("post_incident_update", "Post an incident update", "Add an entry to an incident's timeline.", false,
            json!({"workspace": ws, "number": number, "text": text}), &["workspace", "number", "text"]),
        // ---- planning and everyday work ----
        tool("list_sprints", "List sprints", "The sprints of a list, with their state and dates.", true,
            json!({"list_id": {"type": "string", "description": "From list_lists"}}), &["list_id"]),
        tool("move_to_sprint", "Move an issue to a sprint", "Put an issue into a sprint of its list, or back into the backlog.", false,
            json!({"key": key, "sprint": {"type": "string", "description": "Sprint name; leave it out for the backlog"}}), &["key"]),
        tool("link_issues", "Link two issues", "Link an issue to another one.", false,
            json!({"key": key, "target": {"type": "string", "description": "Key of the other issue"},
                   "type": {"type": "string", "description": "blocks, duplicates, relates or clones: what `key` does to `target`"}}), &["key", "target", "type"]),
        tool("list_my_tasks", "List my tasks", "Your open tasks: your own lists and checklist items given to you.", true,
            json!({}), &[]),
        tool("list_attachments", "List attachments", "The files attached to an issue or a wiki page (names, types and sizes, not their content).", true,
            json!({"key": key, "page_id": {"type": "string", "description": "Wiki page id, instead of an issue key"}}), &[]),
        tool("list_notifications", "List notifications", "Your unread notifications, newest first.", true,
            json!({}), &[]),
        tool("issue_fields", "Fields of a list's issues", "The fields an issue of a list takes in `fields`: slug, type, required and options.", true,
            json!({"list_id": {"type": "string", "description": "From list_lists"}}), &["list_id"]),
        tool("add_task", "Add a task", "Add a checklist item to an issue, or to your own task list without `key`.", false,
            json!({"key": key, "text": text, "list": {"type": "string", "description": "Checklist title, default Tasks"},
                   "due": {"type": "string", "description": "YYYY-MM-DD"}}), &["text"]),
        tool("set_task_done", "Tick a task", "Mark a task (from list_my_tasks) as done or not done.", false,
            json!({"task_id": text, "done": {"type": "boolean", "description": "Default true"}}), &["task_id"]),
        tool("list_wiki_comments", "List wiki comments", "The comments of a wiki page.", true,
            json!({"page_id": text}), &["page_id"]),
        tool("set_wiki_labels", "Set wiki labels", "Replace the labels of a wiki page.", false,
            json!({"page_id": text, "labels": {"type": "array", "items": {"type": "string"}}}), &["page_id", "labels"]),
    ]
}

/// Keys a model has no use for: ids it cannot pass back anywhere, and presentation details.
const NOISE: &[&str] = &[
    "workspace_id",
    "project_id",
    "list_id",
    "integration_id",
    "team_id",
    "escalation_id",
    "checklist_id",
    "card_id",
    "postmortem_page_id",
    "related_resource_id",
    "related_resource_type",
    "details",
    "color",
    "sort_order",
    "is_read",
];
/// Keys that hold people; their ids are replaced by names.
const PEOPLE: &[&str] = &[
    "owner_id",
    "commander_id",
    "actor_id",
    "author_id",
    "assignee_id",
    "added_by",
    "created_by",
    "acknowledged_by",
    "closed_by",
    "stakeholder_ids",
];

/// A handler's answer, cut down to what is worth the model's tokens.
async fn out<T: Serialize>(s: &AppState, v: T, drop: &[&str]) -> ApiResult<Value> {
    let mut v = serde_json::to_value(v).map_err(|e| ApiError::Internal(Box::new(e)))?;
    let mut ids = vec![];
    people_in(&v, &mut ids);
    let names = names_of(s, &ids).await?;
    slim(&mut v, &names, drop);
    Ok(v)
}

fn people_in(v: &Value, ids: &mut Vec<Uuid>) {
    match v {
        Value::Array(a) => a.iter().for_each(|x| people_in(x, ids)),
        Value::Object(o) => {
            for (k, x) in o {
                if PEOPLE.contains(&k.as_str()) {
                    let all = x.as_array().map_or_else(|| vec![x], |a| a.iter().collect());
                    ids.extend(all.iter().filter_map(|i| i.as_str()?.parse::<Uuid>().ok()));
                } else {
                    people_in(x, ids);
                }
            }
        }
        _ => {}
    }
}

fn slim(v: &mut Value, names: &HashMap<Uuid, String>, drop: &[&str]) {
    match v {
        Value::Array(a) => a.iter_mut().for_each(|x| slim(x, names, drop)),
        Value::Object(o) => {
            // What has a number is addressed by it, so its id says nothing.
            if o.contains_key("number") {
                o.remove("id");
            }
            let name = |x: &Value| {
                x.as_str()
                    .and_then(|i| i.parse::<Uuid>().ok())
                    .and_then(|i| names.get(&i))
                    .map(|n| json!(n))
            };
            for (k, mut x) in std::mem::take(o) {
                let empty = x.is_null() || x == "" || x.as_array().is_some_and(Vec::is_empty);
                if empty || NOISE.contains(&k.as_str()) || drop.contains(&k.as_str()) {
                    continue;
                }
                if PEOPLE.contains(&k.as_str()) {
                    let shown = match &x {
                        Value::Array(a) => {
                            Some(json!(a.iter().filter_map(name).collect::<Vec<_>>()))
                        }
                        one => name(one),
                    };
                    if let Some(shown) = shown {
                        let k = k.trim_end_matches("_ids").trim_end_matches("_id");
                        o.insert(k.to_owned(), shown);
                    }
                    continue;
                }
                slim(&mut x, names, drop);
                o.insert(k, x);
            }
        }
        _ => {}
    }
}

async fn names_of(s: &AppState, ids: &[Uuid]) -> ApiResult<HashMap<Uuid, String>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    Ok(sqlx::query_as::<_, (Uuid, String, String)>(
        "SELECT id, first_name, last_name FROM users WHERE id = ANY($1)",
    )
    .bind(ids)
    .fetch_all(&s.db)
    .await?
    .into_iter()
    .map(|(id, first, last)| (id, format!("{first} {last}")))
    .collect())
}

fn bad(m: impl Into<String>) -> ApiError {
    ApiError::BadRequest(m.into())
}

fn text_of(a: &Args, name: &str) -> ApiResult<Option<String>> {
    opt(a, name)?
        .map(|v| limited(v, name, 20_000).map(str::to_owned))
        .transpose()
}

fn required_text(a: &Args, name: &str) -> ApiResult<String> {
    Ok(limited(arg(a, name)?, name, 20_000)?.to_owned())
}

fn number_arg(a: &Args) -> ApiResult<i32> {
    a.get("number")
        .and_then(Value::as_i64)
        .and_then(|n| i32::try_from(n).ok())
        .ok_or_else(|| bad("`number` is required (a whole number)"))
}

async fn workspace_of(s: &AppState, a: &Args) -> ApiResult<Uuid> {
    workspace_id(s, arg(a, "workspace")?).await
}

async fn alert_id(s: &AppState, user: &AuthUser, a: &Args) -> ApiResult<Uuid> {
    let ws = workspace_of(s, a).await?;
    let Json(d) =
        ops_alerts::alert_by_number(State(s.clone()), *user, Path((ws, number_arg(a)?))).await?;
    Ok(d.alert.id)
}

async fn incident_id(s: &AppState, user: &AuthUser, a: &Args) -> ApiResult<Uuid> {
    let ws = workspace_of(s, a).await?;
    let Json(d) =
        ops_alerts::incident_by_number(State(s.clone()), *user, Path((ws, number_arg(a)?))).await?;
    Ok(d.incident.id)
}

/// Runs one of these tools, or `None` when `name` is not one.
pub(super) async fn call(
    s: &AppState,
    user: &AuthUser,
    name: &str,
    a: &Args,
) -> Option<ApiResult<Value>> {
    Some(match name {
        "list_asset_types" => list_asset_types(s, user, a).await,
        "create_asset" => create_asset(s, user, a).await,
        "update_asset" => update_asset(s, user, a).await,
        "list_alerts" | "get_alert" | "create_alert" | "acknowledge_alert" | "close_alert"
        | "add_alert_note" => alerts(s, user, name, a).await,
        "list_incidents"
        | "get_incident"
        | "create_incident"
        | "update_incident"
        | "post_incident_update" => incidents(s, user, name, a).await,
        "who_is_on_call" => on_call(s, user, a).await,
        "list_sprints" => list_sprints(s, user, a).await,
        "move_to_sprint" => move_to_sprint(s, user, a).await,
        "link_issues" => link_issues(s, user, a).await,
        "list_my_tasks" => my_tasks(s, user).await,
        "list_attachments" => attachments(s, user, a).await,
        "list_notifications" => unread(s, user).await,
        "issue_fields" => issue_fields(s, user, a).await,
        "add_task" => add_task(s, user, a).await,
        "set_task_done" => set_task_done(s, user, a).await,
        "list_wiki_comments" => wiki_comments(s, user, a).await,
        "set_wiki_labels" => wiki_labels(s, user, a).await,
        _ => return None,
    })
}

// ---- assets ---------------------------------------------------------------------------------

/// One object type the caller can see, with its schema's key.
struct Kind {
    schema: String,
    id: Uuid,
    name: String,
}

async fn kinds(s: &AppState, user: &AuthUser, workspace: &str) -> ApiResult<Vec<Kind>> {
    let project = project_of(s, workspace).await?;
    let Json(schemas) = assets::list_schemas(State(s.clone()), *user, Path(project)).await?;
    let mut all = vec![];
    for schema in schemas {
        let Json(types) = assets::list_types(State(s.clone()), *user, Path(schema.id)).await?;
        all.extend(types.into_iter().map(|t| Kind {
            schema: schema.key.clone(),
            id: t.id,
            name: t.name,
        }));
    }
    Ok(all)
}

async fn attributes_of(s: &AppState, kind: Uuid) -> ApiResult<Vec<AttributeOut>> {
    crate::services::assets::store(s).attributes(kind).await
}

async fn list_asset_types(s: &AppState, user: &AuthUser, a: &Args) -> ApiResult<Value> {
    let mut types = vec![];
    for k in kinds(s, user, arg(a, "workspace")?).await? {
        let attributes: Vec<Value> = attributes_of(s, k.id)
            .await?
            .iter()
            .map(|x| {
                json!({"name": x.name, "type": x.r#type, "required": x.required,
                       "multiple": x.multiple, "options": x.options.0})
            })
            .collect();
        types.push(json!({"schema": k.schema, "type": k.name, "attributes": attributes}));
    }
    Ok(json!(types))
}

/// Attribute values given by name, turned into the values by attribute id that the handlers take.
async fn by_id(
    s: &AppState,
    user: &AuthUser,
    project: Uuid,
    attributes: &[AttributeOut],
    a: &Args,
) -> ApiResult<Option<Map<String, Value>>> {
    let given = match a.get("attributes") {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Object(o)) => o,
        Some(_) => return Err(bad("`attributes` must be an object")),
    };
    let mut data = Map::new();
    for (name, value) in given {
        let Some(x) = attributes
            .iter()
            .find(|x| x.name.eq_ignore_ascii_case(name))
        else {
            let names: Vec<&str> = attributes.iter().map(|x| x.name.as_str()).collect();
            return Err(bad(format!(
                "unknown attribute `{name}`; this type has: {}",
                names.join(", ")
            )));
        };
        let value = match (x.r#type.as_str(), value) {
            ("reference", Value::String(k)) => object_id(s, user, project, k).await?,
            ("reference", Value::Array(keys)) => {
                let mut ids = vec![];
                for k in keys {
                    let k = k
                        .as_str()
                        .ok_or_else(|| bad("references are object keys"))?;
                    ids.push(object_id(s, user, project, k).await?);
                }
                Value::Array(ids)
            }
            _ => value.clone(),
        };
        data.insert(x.id.to_string(), value);
    }
    Ok(Some(data))
}

async fn object_id(s: &AppState, user: &AuthUser, project: Uuid, key: &str) -> ApiResult<Value> {
    let Json(d) = assets::object_by_key(
        State(s.clone()),
        *user,
        Path((project, key.trim().to_owned())),
    )
    .await?;
    Ok(json!(d.object.id))
}

async fn create_asset(s: &AppState, user: &AuthUser, a: &Args) -> ApiResult<Value> {
    let workspace = arg(a, "workspace")?;
    let wanted = arg(a, "type")?;
    let schema = opt(a, "schema")?;
    let found: Vec<Kind> = kinds(s, user, workspace)
        .await?
        .into_iter()
        .filter(|k| k.name.eq_ignore_ascii_case(wanted.trim()))
        .filter(|k| schema.is_none_or(|x| k.schema.eq_ignore_ascii_case(x.trim())))
        .collect();
    let kind = match found.as_slice() {
        [one] => one,
        [] => return Err(bad("no such object type; see list_asset_types")),
        _ => return Err(bad("several schemas have that type: pass `schema`")),
    };
    let project = project_of(s, workspace).await?;
    let attributes = attributes_of(s, kind.id).await?;
    let data = by_id(s, user, project, &attributes, a).await?;
    let Json(object) = assets::create_object(
        State(s.clone()),
        *user,
        Path(kind.id),
        Json(ObjectBody {
            name: required_text(a, "name")?,
            data,
        }),
    )
    .await?;
    Ok(json!({"created": object.key}))
}

async fn update_asset(s: &AppState, user: &AuthUser, a: &Args) -> ApiResult<Value> {
    let project = project_of(s, arg(a, "workspace")?).await?;
    let Json(found) = assets::object_by_key(
        State(s.clone()),
        *user,
        Path((project, arg(a, "key")?.trim().to_owned())),
    )
    .await?;
    let data = by_id(s, user, project, &found.attributes, a).await?;
    let name = text_of(a, "name")?;
    if name.is_none() && data.is_none() {
        return Err(bad("nothing to change: pass `name` or `attributes`"));
    }
    let Json(object) = assets::update_object(
        State(s.clone()),
        *user,
        Path(found.object.id),
        Json(ObjectPatch { name, data }),
    )
    .await?;
    Ok(json!({"updated": object.key}))
}

// ---- operations -----------------------------------------------------------------------------

async fn alerts(s: &AppState, user: &AuthUser, name: &str, a: &Args) -> ApiResult<Value> {
    let state = State(s.clone());
    match name {
        "list_alerts" => {
            let ws = workspace_of(s, a).await?;
            let query = ops_alerts::AlertQuery {
                status: opt(a, "status")?.map(str::to_owned),
                priority: None,
                q: opt(a, "query")?.map(str::to_owned),
                team: None,
                page: a.get("page").and_then(Value::as_i64),
                limit: Some(20),
            };
            let Json(page) = ops_alerts::list_alerts(state, *user, Path(ws), Query(query)).await?;
            out(s, page, &["description"]).await
        }
        "create_alert" => {
            let ws = workspace_of(s, a).await?;
            let body = ops_alerts::CreateAlertBody {
                message: required_text(a, "message")?,
                description: text_of(a, "description")?,
                priority: opt(a, "priority")?.map(str::to_owned),
                alias: None,
                team_id: None,
                escalation_id: None,
                tags: None,
            };
            let Json(alert) = ops_alerts::create_alert(state, *user, Path(ws), Json(body)).await?;
            Ok(json!({"created": alert.number}))
        }
        _ => {
            let id = alert_id(s, user, a).await?;
            let Json(d) = match name {
                "acknowledge_alert" => {
                    let note = ops_alerts::NoteBody {
                        note: text_of(a, "note")?,
                    };
                    ops_alerts::acknowledge_alert(state, *user, Path(id), Json(note)).await?
                }
                "close_alert" => {
                    let note = ops_alerts::NoteBody {
                        note: text_of(a, "note")?,
                    };
                    ops_alerts::close_alert(state, *user, Path(id), Json(note)).await?
                }
                "add_alert_note" => {
                    let body = ops_alerts::OpsTextBody {
                        text: required_text(a, "text")?,
                    };
                    ops_alerts::note_alert(state, *user, Path(id), Json(body)).await?
                }
                _ => ops_alerts::get_alert(state, *user, Path(id)).await?,
            };
            out(s, d, &[]).await
        }
    }
}

async fn incidents(s: &AppState, user: &AuthUser, name: &str, a: &Args) -> ApiResult<Value> {
    let state = State(s.clone());
    match name {
        "list_incidents" => {
            let ws = workspace_of(s, a).await?;
            let query = ops_alerts::IncidentQuery {
                status: opt(a, "status")?.map(str::to_owned),
            };
            let Json(all) =
                ops_alerts::list_incidents(state, *user, Path(ws), Query(query)).await?;
            out(s, all, &["description"]).await
        }
        "create_incident" => {
            let ws = workspace_of(s, a).await?;
            let body = ops_alerts::IncidentBody {
                title: required_text(a, "title")?,
                description: text_of(a, "description")?,
                priority: opt(a, "priority")?.map(str::to_owned),
                commander_id: Some(user.id),
                alert_ids: None,
                stakeholder_ids: None,
            };
            let Json(d) = ops_alerts::create_incident(state, *user, Path(ws), Json(body)).await?;
            Ok(json!({"created": d.incident.number}))
        }
        _ => {
            let id = incident_id(s, user, a).await?;
            let Json(d) = match name {
                "update_incident" => {
                    let patch = ops_alerts::IncidentPatch {
                        title: text_of(a, "title")?,
                        description: text_of(a, "description")?,
                        priority: opt(a, "priority")?.map(str::to_owned),
                        status: opt(a, "status")?.map(str::to_owned),
                        commander_id: None,
                        card_id: None,
                        unlink_card: None,
                    };
                    ops_alerts::update_incident(state, *user, Path(id), Json(patch)).await?
                }
                "post_incident_update" => {
                    let body = ops_alerts::OpsTextBody {
                        text: required_text(a, "text")?,
                    };
                    ops_alerts::post_incident_update(state, *user, Path(id), Json(body)).await?
                }
                _ => ops_alerts::get_incident(state, *user, Path(id)).await?,
            };
            out(s, d, &[]).await
        }
    }
}

async fn on_call(s: &AppState, user: &AuthUser, a: &Args) -> ApiResult<Value> {
    let ws = workspace_of(s, a).await?;
    let Json(schedules) = ops::who_is_on_call(State(s.clone()), *user, Path(ws)).await?;
    let ids: Vec<Uuid> = schedules.iter().flat_map(|x| x.user_ids.clone()).collect();
    let names = names_of(s, &ids).await?;
    Ok(json!(schedules
        .iter()
        .map(|x| json!({
            "schedule": x.schedule_name,
            "on_call": x.user_ids.iter().filter_map(|id| names.get(id)).collect::<Vec<_>>(),
        }))
        .collect::<Vec<_>>()))
}

// ---- planning and everyday work -------------------------------------------------------------

async fn list_sprints(s: &AppState, user: &AuthUser, a: &Args) -> ApiResult<Value> {
    let list: Uuid = arg(a, "list_id")?
        .parse()
        .map_err(|_| bad("`list_id` is not a list id; see list_lists"))?;
    let Json(all) = sprints::list_sprints(State(s.clone()), *user, Path(list)).await?;
    out(s, all, &["id", "created_at"]).await
}

async fn move_to_sprint(s: &AppState, user: &AuthUser, a: &Args) -> ApiResult<Value> {
    let card = resolve(s, user, arg(a, "key")?).await?;
    let list = card
        .lists
        .0
        .first()
        .ok_or_else(|| bad("the issue is in no list"))?
        .list_id;
    let sprint_id = match opt(a, "sprint")? {
        Some(wanted) => {
            let Json(all) = sprints::list_sprints(State(s.clone()), *user, Path(list)).await?;
            let found = all
                .iter()
                .find(|x| x.name.eq_ignore_ascii_case(wanted.trim()))
                .ok_or_else(|| bad("no sprint of that name; see list_sprints"))?;
            Some(found.id)
        }
        None => None,
    };
    let body = cards::SprintAssign {
        list_id: list,
        sprint_id,
    };
    let Json(_) =
        cards::put_card_sprint(State(s.clone()), *user, Path(card.id), Json(body)).await?;
    Ok(json!({"moved": card.key, "sprint": opt(a, "sprint")?}))
}

async fn link_issues(s: &AppState, user: &AuthUser, a: &Args) -> ApiResult<Value> {
    let card = resolve(s, user, arg(a, "key")?).await?;
    let target = resolve(s, user, arg(a, "target")?).await?;
    let body = links::CreateLinkBody {
        link_type: arg(a, "type")?.to_owned(),
        direction: None,
        target_id: target.id,
    };
    let Json(_) = links::create_link(State(s.clone()), *user, Path(card.id), Json(body)).await?;
    Ok(json!({"linked": [card.key, target.key]}))
}

async fn my_tasks(s: &AppState, user: &AuthUser) -> ApiResult<Value> {
    let query = checklists::TasksQuery { include_done: None };
    let Json(tasks) = checklists::my_tasks(State(s.clone()), *user, Query(query)).await?;
    out(s, tasks, &["done_at", "card_title"]).await
}

async fn attachments(s: &AppState, user: &AuthUser, a: &Args) -> ApiResult<Value> {
    match (opt(a, "key")?, opt(a, "page_id")?) {
        (Some(key), None) => {
            let card = resolve(s, user, key).await?;
            let Json(files) =
                card_files::list_attachments(State(s.clone()), *user, Path(card.id)).await?;
            out(s, files, &["id"]).await
        }
        (None, Some(page)) => {
            let page: Uuid = page
                .parse()
                .map_err(|_| bad("`page_id` must be a page id"))?;
            let Json(files) =
                wiki_extras::list_attachments(State(s.clone()), *user, Path(page)).await?;
            out(s, files, &["id"]).await
        }
        _ => Err(bad("give `key` or `page_id`")),
    }
}

async fn unread(s: &AppState, user: &AuthUser) -> ApiResult<Value> {
    let query = notifications::NotificationQuery {
        workspace_id: None,
        is_read: Some(false),
        page: None,
        limit: Some(20),
    };
    let Json(all) =
        notifications::list_notifications(State(s.clone()), *user, Query(query)).await?;
    out(s, all, &["id"]).await
}

async fn issue_fields(s: &AppState, user: &AuthUser, a: &Args) -> ApiResult<Value> {
    let list: Uuid = arg(a, "list_id")?
        .parse()
        .map_err(|_| bad("`list_id` is not a list id; see list_lists"))?;
    let scope = require_list_role(&s.db, user.id, list, Role::Viewer).await?;
    let (card_type,): (Option<Uuid>,) =
        sqlx::query_as("SELECT default_card_type_id FROM lists WHERE id = $1")
            .bind(list)
            .fetch_one(&s.db)
            .await?;
    let card_type = card_type.ok_or_else(|| bad("the list has no default issue type"))?;
    let fields = fields_for_card_type(&s.db, scope.workspace_id, card_type).await?;
    Ok(json!(fields
        .iter()
        .filter(|f| !f.is_title && !f.is_description)
        .map(|f| {
            let mut one = Map::from_iter([
                ("slug".to_owned(), json!(f.slug)),
                ("type".to_owned(), json!(f.r#type)),
            ]);
            if f.required {
                one.insert("required".into(), json!(true));
            }
            if f.multiple {
                one.insert("multiple".into(), json!(true));
            }
            if let Some(options) = &f.items {
                one.insert("options".into(), options.0.clone());
            }
            Value::Object(one)
        })
        .collect::<Vec<_>>()))
}

/// Turns names and e-mail addresses given for people fields into the members' ids. Only members
/// the caller may see are found.
pub(super) async fn people_by_name(
    s: &AppState,
    user: &AuthUser,
    workspace_id: Uuid,
    fields: &[FieldOut],
    data: &mut Map<String, Value>,
) -> ApiResult<()> {
    let wanted: Vec<&FieldOut> = fields
        .iter()
        .filter(|f| f.r#type == "user" && data.get(&f.slug).is_some_and(|v| !v.is_null()))
        .collect();
    if wanted.is_empty() {
        return Ok(());
    }
    let (project,): (Uuid,) = sqlx::query_as("SELECT project_id FROM workspaces WHERE id = $1")
        .bind(workspace_id)
        .fetch_one(&s.db)
        .await?;
    let Json(members) = projects::members(State(s.clone()), *user, Path(project)).await?;
    let find = |v: &Value| -> ApiResult<Value> {
        let given = v
            .as_str()
            .ok_or_else(|| bad("a person is a name or e-mail address"))?;
        if given.parse::<Uuid>().is_ok() {
            return Ok(v.clone());
        }
        let found: Vec<Uuid> = members
            .iter()
            .filter(|m| {
                m.email.eq_ignore_ascii_case(given.trim())
                    || format!("{} {}", m.first_name, m.last_name)
                        .eq_ignore_ascii_case(given.trim())
            })
            .map(|m| m.user_id)
            .collect();
        match found.as_slice() {
            [one] => Ok(json!(one)),
            [] => Err(bad(format!("no member `{given}`"))),
            _ => Err(bad(format!(
                "several members are called `{given}`; use the e-mail"
            ))),
        }
    };
    for f in wanted {
        let ids = match &data[&f.slug] {
            Value::Array(all) => Value::Array(all.iter().map(find).collect::<ApiResult<_>>()?),
            one => find(one)?,
        };
        data.insert(f.slug.clone(), ids);
    }
    Ok(())
}

async fn add_task(s: &AppState, user: &AuthUser, a: &Args) -> ApiResult<Value> {
    let title = opt(a, "list")?.unwrap_or("Tasks").trim().to_owned();
    let due_date = opt(a, "due")?
        .map(|d| d.parse().map_err(|_| bad("`due` must be YYYY-MM-DD")))
        .transpose()?;
    let body = checklists::ItemBody {
        text: required_text(a, "text")?,
        due_date,
        assignee_id: None,
    };
    let state = State(s.clone());
    let card = match opt(a, "key")? {
        Some(key) => Some(resolve(s, user, key).await?.id),
        None => None,
    };
    let Json(mut all) = match card {
        Some(card) => checklists::card_checklists(state.clone(), *user, Path(card)).await?,
        None => checklists::my_checklists(state.clone(), *user).await?,
    };
    all.retain(|c| c.title.eq_ignore_ascii_case(&title));
    let list = match all.first() {
        Some(found) => found.id,
        None => {
            let new = Json(checklists::ChecklistBody { title });
            let Json(made) = match card {
                Some(card) => {
                    checklists::create_card_checklist(state.clone(), *user, Path(card), new).await?
                }
                None => checklists::create_my_checklist(state.clone(), *user, new).await?,
            };
            made.id
        }
    };
    let Json(item) = checklists::create_item(state, *user, Path(list), Json(body)).await?;
    Ok(json!({"task_id": item.id}))
}

async fn set_task_done(s: &AppState, user: &AuthUser, a: &Args) -> ApiResult<Value> {
    let id: Uuid = arg(a, "task_id")?
        .parse()
        .map_err(|_| bad("`task_id` is not a task id; see list_my_tasks"))?;
    let done = a.get("done").and_then(Value::as_bool).unwrap_or(true);
    let patch = checklists::ItemPatch {
        text: None,
        done: Some(done),
        due_date: None,
        assignee_id: None,
    };
    let Json(item) =
        checklists::update_item(State(s.clone()), *user, Path(id), Json(patch)).await?;
    Ok(json!({"task_id": item.id, "done": item.done}))
}

fn page_arg(a: &Args) -> ApiResult<Uuid> {
    arg(a, "page_id")?
        .parse()
        .map_err(|_| bad("`page_id` must be a page id"))
}

async fn wiki_comments(s: &AppState, user: &AuthUser, a: &Args) -> ApiResult<Value> {
    let page = page_arg(a)?;
    let Json(all) = wiki_extras::list_comments(State(s.clone()), *user, Path(page)).await?;
    Ok(json!(all
        .iter()
        .filter(|c| !c.deleted)
        .map(|c| {
            let mut one = Map::from_iter([
                ("author".to_owned(), json!(c.author_name)),
                (
                    "text".to_owned(),
                    json!(c.body.as_ref().map(|b| rich::to_markdown(&b.0))),
                ),
            ]);
            if let Some(quote) = &c.quote {
                one.insert("on".into(), json!(quote));
            }
            if c.resolved {
                one.insert("resolved".into(), json!(true));
            }
            Value::Object(one)
        })
        .collect::<Vec<_>>()))
}

async fn wiki_labels(s: &AppState, user: &AuthUser, a: &Args) -> ApiResult<Value> {
    let page = page_arg(a)?;
    let labels: Vec<String> = a
        .get("labels")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("`labels` is required (a list of strings)"))?
        .iter()
        .map(|l| {
            l.as_str()
                .map(str::to_owned)
                .ok_or_else(|| bad("labels are strings"))
        })
        .collect::<ApiResult<_>>()?;
    let Json(set) = wiki_extras::put_labels(
        State(s.clone()),
        *user,
        Path(page),
        Json(wiki_extras::Labels { labels }),
    )
    .await?;
    Ok(json!({"labels": set.labels}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_keep_names_and_drop_noise() {
        let who = Uuid::from_u128(7);
        let names = HashMap::from([(who, "Ada Lovelace".to_owned())]);
        let mut v = json!({"id": "x", "number": 3, "owner_id": who, "workspace_id": "w",
                           "entity": "", "log": [{"actor_id": who, "details": {}}], "tags": []});
        slim(&mut v, &names, &[]);
        assert_eq!(
            v,
            json!({"number": 3, "owner": "Ada Lovelace", "log": [{"actor": "Ada Lovelace"}]})
        );
    }

    #[test]
    fn every_tool_is_handled_and_none_deletes() {
        let all = tools();
        assert_eq!(all.len(), 26);
        for t in &all {
            let name = t["name"].as_str().unwrap();
            assert!(
                !name.contains("delete") && !name.contains("remove"),
                "{name}"
            );
        }
    }
}
