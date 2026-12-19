//! The engine: matches domain events to automations, runs their steps with the owner's rights,
//! and substitutes placeholders (plain path lookups, never evaluated).

use serde_json::{json, Map, Value};
use sqlx::types::Json as SqlJson;
use uuid::Uuid;

use crate::{
    error::{ApiError, ApiResult},
    routes::cards::{create_card_in_list, set_card_stage, update_card_data, CreateCardBody},
    security::authz::{require_role, Role, Scope},
    services::events::{emit, Event, MAX_DEPTH},
    state::AppState,
};

use super::bad;

// ---- engine ---------------------------------------------------------------------------------

/// Replace `{{trigger.a.b}}` with the (stringified) value found at that path. No expressions.
/// `{{issue.…}}` is short for `{{trigger.issue.…}}`.
pub fn substitute(value: &Value, trigger: &Value) -> Value {
    match value {
        Value::String(s) => {
            let s = &s
                .replace("{{issue.", "{{trigger.issue.")
                .replace("{{issue}}", "{{trigger.issue}}")
                .replace("{{webhookResponse.", "{{trigger.webhookResponse.");
            // Whole-string placeholder keeps the original JSON type (e.g. a user id array).
            if let Some(path) = s
                .strip_prefix("{{trigger.")
                .and_then(|r| r.strip_suffix("}}"))
                .filter(|p| !p.contains("{{"))
            {
                return lookup(trigger, path).cloned().unwrap_or(Value::Null);
            }
            let mut out = String::new();
            let mut rest = s.as_str();
            while let Some(start) = rest.find("{{trigger.") {
                out.push_str(&rest[..start]);
                let after = &rest[start + 10..];
                match after.find("}}") {
                    Some(end) => {
                        let repl = lookup(trigger, &after[..end])
                            .map(|v| match v {
                                Value::String(x) => x.clone(),
                                Value::Null => String::new(),
                                o => o.to_string(),
                            })
                            .unwrap_or_default();
                        out.push_str(&repl);
                        rest = &after[end + 2..];
                    }
                    None => {
                        out.push_str(&rest[start..]);
                        rest = "";
                    }
                }
            }
            out.push_str(rest);
            Value::String(out)
        }
        Value::Array(a) => Value::Array(a.iter().map(|v| substitute(v, trigger)).collect()),
        Value::Object(o) => Value::Object(
            o.iter()
                .map(|(k, v)| (k.clone(), substitute(v, trigger)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// The headers a person added to a web request: `[{"name": "Authorization", "value": "Bearer …"}]`.
/// A few are the server's own business, and none may start with `x-work-` (those say who sent it).
fn custom_headers(cfg: &Value) -> ApiResult<Vec<(String, String)>> {
    const OWN: [&str; 8] = [
        "host",
        "content-length",
        "transfer-encoding",
        "connection",
        "upgrade",
        "te",
        "trailer",
        "proxy-authorization",
    ];
    let Some(list) = cfg.get("headers").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    if list.len() > 20 {
        return Err(bad("send_webhook takes at most 20 headers"));
    }
    let mut out = Vec::new();
    for h in list {
        let name = h["name"].as_str().unwrap_or_default().trim();
        if name.is_empty() {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        if OWN.contains(&lower.as_str()) || lower.starts_with("x-work-") {
            return Err(bad(format!("the header `{name}` cannot be set")));
        }
        if reqwest::header::HeaderName::from_bytes(name.as_bytes()).is_err() {
            return Err(bad(format!("`{name}` is not a valid header name")));
        }
        let value = match &h["value"] {
            Value::String(v) => v.clone(),
            Value::Null => String::new(),
            o => o.to_string(),
        };
        if value.len() > 2000 || value.chars().any(|c| c.is_control()) {
            return Err(bad(format!(
                "the value of the header `{name}` is not valid"
            )));
        }
        out.push((lower, value));
    }
    Ok(out)
}

fn lookup<'a>(root: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(root, |cur, part| match cur {
        Value::Object(o) => o.get(part),
        Value::Array(a) => part.parse::<usize>().ok().and_then(|i| a.get(i)),
        _ => None,
    })
}

fn ids_of(v: &Value) -> Vec<String> {
    match v {
        Value::Array(a) => a
            .iter()
            .filter_map(|x| x.as_str().map(str::to_owned))
            .collect(),
        Value::String(s) => vec![s.clone()],
        _ => vec![],
    }
}

/// Does the event satisfy the trigger configuration?
/// As in Jira, a rule does not react to what a rule did, unless it says `allow_rule_trigger`.
/// Without this, a rule that comments on new comments runs until the depth limit stops it.
fn may_start(cfg: &Value, depth: u8) -> bool {
    depth == 0 || cfg["allow_rule_trigger"] == json!(true)
}

fn trigger_matches(kind: &str, cfg: &Value, ev: &Value) -> bool {
    let want = |k: &str| {
        cfg.get(k)
            .filter(|v| !v.is_null() && v.as_str() != Some(""))
    };
    match kind {
        // `date_arrives` cards are selected by the scheduler's query, not by an event.
        "card_created" | "comment_created" | "comment_updated" | "comment_deleted"
        | "card_deleted" | "attachment_added" | "attachment_removed" | "webhook"
        | "date_arrives" | "manual" | "scheduled" => true,
        "field_updated" => {
            if let Some(f) = want("field") {
                if ev["field"].as_str() != f.as_str() {
                    return false;
                }
            }
            if let Some(f) = want("from") {
                if &ev["oldValue"] != f {
                    return false;
                }
            }
            if let Some(t) = want("to") {
                if &ev["newValue"] != t {
                    return false;
                }
            }
            true
        }
        "stage_changed" => {
            let ok = |k: &str, actual: &Value| {
                want(k).is_none_or(|w| ids_of(w).iter().any(|i| actual.as_str() == Some(i)))
            };
            ok("from", &ev["oldValue"]) && ok("to", &ev["newValue"])
        }
        "assignee_added" | "assignee_removed" => {
            let (old, new) = (ids_of(&ev["oldValue"]), ids_of(&ev["newValue"]));
            let changed: Vec<&String> = if kind == "assignee_added" {
                new.iter().filter(|u| !old.contains(u)).collect()
            } else {
                old.iter().filter(|u| !new.contains(u)).collect()
            };
            !changed.is_empty()
                && want("user_id")
                    .is_none_or(|w| changed.iter().any(|u| w.as_str() == Some(u.as_str())))
        }
        _ => false,
    }
}

pub async fn handle_event(s: &AppState, event: &Event) -> Result<(), sqlx::Error> {
    let (card_id, workspace_id, depth, _list_hint, mut kinds, payload): (
        Uuid,
        Uuid,
        u8,
        Option<Uuid>,
        Vec<&str>,
        Value,
    ) = match event {
        Event::CardCreated {
            card_id,
            workspace_id,
            list_id,
            depth,
            ..
        } => (
            *card_id,
            *workspace_id,
            *depth,
            Some(*list_id),
            vec!["card_created"],
            json!({"type": "card_created"}),
        ),
        Event::FieldUpdated {
            card_id,
            workspace_id,
            slug,
            old,
            new,
            actor,
            depth,
            ..
        } => {
            let mut k = vec!["field_updated"];
            // Assignee triggers are field updates on the assignee field.
            let is_assignee: Option<(bool,)> = sqlx::query_as("SELECT f.is_assignee FROM fields f WHERE f.workspace_id = $1 AND f.slug = $2 AND f.deleted_at IS NULL LIMIT 1").bind(workspace_id).bind(slug).fetch_optional(&s.db).await?;
            if is_assignee.is_some_and(|x| x.0) {
                k.push("assignee_added");
                k.push("assignee_removed");
            }
            (
                *card_id,
                *workspace_id,
                *depth,
                None,
                k,
                json!({"type": "field_updated", "field": slug, "oldValue": old, "newValue": new, "actorId": actor}),
            )
        }
        Event::StageUpdated {
            card_id,
            workspace_id,
            list_id,
            from,
            to,
            actor,
            depth,
            ..
        } => (
            *card_id,
            *workspace_id,
            *depth,
            Some(*list_id),
            vec!["stage_changed"],
            json!({"type": "stage_changed", "oldValue": from, "newValue": to, "actorId": actor}),
        ),
        Event::CommentCreated {
            card_id,
            workspace_id,
            activity_id,
            actor,
            depth,
            ..
        } => (
            *card_id,
            *workspace_id,
            *depth,
            None,
            vec!["comment_created"],
            json!({"type": "comment_created", "activityId": activity_id, "actorId": actor}),
        ),
        Event::CardChanged {
            card_id,
            workspace_id,
            kind,
            detail,
            actor,
            depth,
        } => {
            let mut p = json!({"type": kind, "actorId": actor});
            if let (Some(p), Some(d)) = (p.as_object_mut(), detail.as_object()) {
                p.extend(d.clone());
            }
            (*card_id, *workspace_id, *depth, None, vec![*kind], p)
        }
    };
    if depth >= MAX_DEPTH {
        return Ok(());
    }
    kinds.dedup();

    let autos: Vec<(Uuid, String, SqlJson<Value>, Option<Uuid>)> = sqlx::query_as(
        "SELECT id, trigger_type, trigger_config, created_by FROM automations
         WHERE workspace_id = $1 AND is_enabled AND deleted_at IS NULL AND trigger_type = ANY($2)",
    )
    .bind(workspace_id)
    .bind(kinds.iter().map(|k| k.to_string()).collect::<Vec<_>>())
    .fetch_all(&s.db)
    .await?;
    for (id, kind, SqlJson(cfg), creator) in autos {
        if !may_start(&cfg, depth) || !trigger_matches(&kind, &cfg, &payload) {
            continue;
        }
        // One automation failing must not keep the others that match this event from running.
        let ran = async {
            if !card_in_scope(s, id, card_id).await? {
                return Ok(());
            }
            run(
                s,
                RunInput {
                    automation: id,
                    creator,
                    card_id: Some(card_id),
                    workspace_id,
                    trigger: payload.clone(),
                    depth,
                },
            )
            .await
            .map(|_| ())
        }
        .await;
        if let Err(e) = ran {
            tracing::warn!(error = %e, automation = %id, %card_id, "automation run failed");
        }
    }
    Ok(())
}

/// Location filter: the card must be in a list covered by the automation (or none are configured).
pub(crate) async fn card_in_scope(
    s: &AppState,
    automation: Uuid,
    card_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let (in_scope,): (bool,) = sqlx::query_as(
        "SELECT (NOT EXISTS (SELECT 1 FROM automation_locations WHERE automation_id = $1)) OR EXISTS (
            SELECT 1 FROM card_lists cl JOIN lists l ON l.id = cl.list_id JOIN automation_locations al ON al.automation_id = $1
             AND ((al.location_type = 'list' AND al.location_id = l.id) OR (al.location_type = 'space' AND al.location_id = l.space_id))
            WHERE cl.card_id = $2)")
        .bind(automation)
        .bind(card_id)
        .fetch_one(&s.db)
        .await?;
    Ok(in_scope)
}

/// Runs an automation for a card on behalf of the scheduler (depth 0, like a webhook).
pub(crate) async fn run_scheduled(
    s: &AppState,
    automation: Uuid,
    creator: Option<Uuid>,
    card_id: Option<Uuid>,
    workspace_id: Uuid,
    trigger: Value,
) -> Result<Uuid, sqlx::Error> {
    run(
        s,
        RunInput {
            automation,
            creator,
            card_id,
            workspace_id,
            trigger,
            depth: 0,
        },
    )
    .await
}

/// Everything a run needs to know about what triggered it.
pub(super) struct RunInput {
    pub(super) automation: Uuid,
    pub(super) creator: Option<Uuid>,
    /// Absent for webhook triggers that do not name a card.
    pub(super) card_id: Option<Uuid>,
    pub(super) workspace_id: Uuid,
    pub(super) trigger: Value,
    pub(super) depth: u8,
}

pub(super) async fn start_run(s: &AppState, input: &RunInput) -> Result<Uuid, sqlx::Error> {
    let run_id = Uuid::new_v4();
    sqlx::query("INSERT INTO automation_runs (id, automation_id, card_id, status) VALUES ($1,$2,$3,'running')")
        .bind(run_id)
        .bind(input.automation)
        .bind(input.card_id)
        .execute(&s.db)
        .await?;
    Ok(run_id)
}

pub(super) async fn finish_run(
    s: &AppState,
    run_id: Uuid,
    input: &RunInput,
) -> Result<(), sqlx::Error> {
    let result = execute_steps(s, run_id, input).await;
    let (status, error) = match result {
        Ok(None) => ("completed", None),
        // A condition that is not met ends the rule quietly: nothing went wrong.
        Ok(Some(why)) => ("stopped", Some(why)),
        Err(e) => (
            "failed",
            Some(e.to_string().chars().take(500).collect::<String>()),
        ),
    };
    sqlx::query(
        "UPDATE automation_runs SET status = $2, error = $3, finished_at = now() WHERE id = $1",
    )
    .bind(run_id)
    .bind(status)
    .bind(error)
    .execute(&s.db)
    .await?;
    Ok(())
}

async fn run(s: &AppState, input: RunInput) -> Result<Uuid, sqlx::Error> {
    let run_id = start_run(s, &input).await?;
    finish_run(s, run_id, &input).await?;
    Ok(run_id)
}

/// Key used to sign outbound webhooks of one automation. Derived from the server secret, so it
/// needs no storage; admins can read it (session only) to verify signatures on the receiving side.
pub fn signing_key(jwt_secret: &[u8], automation: Uuid) -> Vec<u8> {
    use hmac::{Hmac, KeyInit, Mac};
    let mut mac =
        Hmac::<sha2::Sha256>::new_from_slice(jwt_secret).expect("HMAC accepts any key length");
    mac.update(format!("webhook-signing:{automation}").as_bytes());
    mac.finalize().into_bytes().to_vec()
}

pub fn sign(key: &[u8], body: &[u8]) -> String {
    use hmac::{Hmac, KeyInit, Mac};
    let mut mac = Hmac::<sha2::Sha256>::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(body);
    format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
}

fn plain_text_to_html(text: &str) -> String {
    format!(
        "<p>{}</p>",
        crate::services::mailer::escape_html(text)
            .replace("\r\n", "\n")
            .replace('\n', "<br>")
    )
}

/// Runs the steps. `Ok(Some(reason))`: a condition was not met and the rule stopped there.
async fn execute_steps(s: &AppState, run_id: Uuid, input: &RunInput) -> ApiResult<Option<String>> {
    let RunInput {
        automation,
        creator,
        card_id,
        workspace_id,
        trigger,
        depth,
    } = input;
    let (automation, workspace_id, depth) = (*automation, *workspace_id, *depth);
    let project: (Uuid,) = sqlx::query_as("SELECT project_id FROM workspaces WHERE id = $1")
        .bind(workspace_id)
        .fetch_one(&s.db)
        .await?;
    // The automation acts with its creator's authority, and only while they still have it.
    let creator = creator.ok_or_else(|| bad("automation has no owner any more"))?;
    require_role(&s.db, creator, project.0, Role::Member)
        .await
        .map_err(|_| bad("automation owner no longer has access"))?;
    let scope = Scope {
        project_id: project.0,
        workspace_id,
    };
    let steps: Vec<(String, SqlJson<Value>)> =
        sqlx::query_as("SELECT action_type, config FROM automation_steps WHERE automation_id = $1 ORDER BY sort_order").bind(automation).fetch_all(&s.db).await?;

    let mut ctx = json!({});
    ctx.as_object_mut()
        .unwrap()
        .extend(trigger.as_object().cloned().unwrap_or_default());
    if let Some(card) = card_id {
        ctx["card"] = json!({"id": card});
        // Current card data for placeholders, e.g. {{trigger.card.data.title}}.
        if let Some((SqlJson(data), key)) = sqlx::query_as::<_, (SqlJson<Value>, String)>(
            "SELECT c.data, w.key_prefix || '-' || c.number FROM cards c JOIN workspaces w ON w.id = c.workspace_id WHERE c.id = $1",
        )
        .bind(card)
        .fetch_optional(&s.db)
        .await?
        {
            ctx["card"]["data"] = data;
            ctx["card"]["key"] = json!(key);
        }
    }
    // Readable values: who, a link, what changed as text (see `context`).
    super::context::enrich(s, &mut ctx, workspace_id, *card_id).await?;
    let need_card = || {
        card_id.ok_or_else(|| bad("this action needs a card: send `card_id` in the webhook body"))
    };
    let next = depth + 1;
    // An `else_branch` step splits the rule: when a condition fails, the run goes on after the next
    // one (where more conditions make it an "else if"); when a branch was run, the rule ends there.
    let mut skip_to = 0;
    for (at, (action, SqlJson(raw))) in steps.iter().enumerate() {
        if at < skip_to {
            continue;
        }
        if action == "else_branch" {
            if at == skip_to && skip_to > 0 {
                continue;
            }
            return Ok(None);
        }
        let cfg = substitute(raw, &ctx);
        match action.as_str() {
            // Conditions in a row are one "if", answered at its first step.
            "condition" if at > 0 && steps[at - 1].0 == "condition" => {}
            "condition" => {
                let run: Vec<Value> = steps[at..]
                    .iter()
                    .take_while(|(a, _)| a == "condition")
                    .map(|(_, SqlJson(c))| substitute(c, &ctx))
                    .collect();
                // What a condition can ask about besides the fields.
                let mut data = ctx["card"]["data"].as_object().cloned().unwrap_or_default();
                if let Some(c) = card_id {
                    let kind: Option<(String,)> =
                        sqlx::query_as("SELECT card_type_id::text FROM cards WHERE id = $1")
                            .bind(c)
                            .fetch_optional(&s.db)
                            .await?;
                    data.insert("$type".into(), json!(kind.map(|k| k.0)));
                }
                data.insert("$initiator".into(), ctx["actor"]["id"].clone());
                let stage: Option<(String,)> = match card_id {
                    Some(c) => {
                        sqlx::query_as(
                            "SELECT cl.list_stage_id::text FROM card_lists cl WHERE cl.card_id = $1 LIMIT 1",
                        )
                        .bind(c)
                        .fetch_optional(&s.db)
                        .await?
                    }
                    None => None,
                };
                if let Some(unmet) = unmet_condition(
                    &run,
                    &Value::Object(data),
                    stage.as_ref().map(|x| x.0.as_str()),
                ) {
                    match steps[at..].iter().position(|(a, _)| a == "else_branch") {
                        Some(e) => skip_to = at + e,
                        None => {
                            return Ok(Some(format!(
                                "condition not met: {}",
                                describe_condition(unmet)
                            )))
                        }
                    }
                }
            }
            "clone_card" => {
                let card_id = need_card()?;
                let src: Option<(SqlJson<Value>, Uuid, Uuid, Option<Uuid>)> = sqlx::query_as(
                    "SELECT c.data, c.card_type_id, cl.list_id, cl.list_stage_id
                       FROM cards c JOIN card_lists cl ON cl.card_id = c.id
                      WHERE c.id = $1 AND c.deleted_at IS NULL ORDER BY cl.created_at LIMIT 1",
                )
                .bind(card_id)
                .fetch_optional(&s.db)
                .await?;
                let (SqlJson(data), card_type, list, stage) =
                    src.ok_or_else(|| bad("card is in no list"))?;
                crate::security::authz::require_list_role(&s.db, creator, list, Role::Member)
                    .await
                    .map_err(|_| bad("automation owner cannot write to that list"))?;
                let mut data = data.as_object().cloned().unwrap_or_default();
                let prefix = cfg["prefix"].as_str().unwrap_or("CLONE - ");
                if let Some(Value::String(t)) = data.get("title").cloned() {
                    data.insert("title".into(), json!(format!("{prefix}{t}")));
                }
                let made = create_card_in_list(
                    s,
                    list,
                    &scope,
                    CreateCardBody {
                        card_type_id: Some(card_type),
                        data,
                        stage_id: stage,
                        parent_id: None,
                    },
                    None,
                    true,
                    next,
                )
                .await?;
                sqlx::query(
                    "INSERT INTO card_links (id, source_card_id, target_card_id, link_type, created_by)
                     VALUES ($1,$2,$3,'clones',$4) ON CONFLICT DO NOTHING",
                )
                .bind(Uuid::new_v4())
                .bind(made.id)
                .bind(card_id)
                .bind(creator)
                .execute(&s.db)
                .await?;
            }
            "link_issues" => {
                let card_id = need_card()?;
                let kind = cfg["link_type"].as_str().unwrap_or("relates");
                if !["blocks", "duplicates", "relates", "clones"].contains(&kind) {
                    return Err(bad("link_issues needs a known `link_type`"));
                }
                let key = cfg["issue_key"]
                    .as_str()
                    .ok_or_else(|| bad("link_issues needs `issue_key`"))?;
                let (prefix, number) = key
                    .rsplit_once('-')
                    .and_then(|(p, n)| n.trim().parse::<i32>().ok().map(|n| (p.trim(), n)))
                    .ok_or_else(|| bad("link_issues needs `issue_key` like WORK-12"))?;
                let (own,): (String,) =
                    sqlx::query_as("SELECT key_prefix FROM workspaces WHERE id = $1")
                        .bind(workspace_id)
                        .fetch_one(&s.db)
                        .await?;
                if !own.eq_ignore_ascii_case(prefix) {
                    return Err(bad("link_issues can link issues of this board only"));
                }
                let other: Option<(Uuid,)> = sqlx::query_as(
                    "SELECT id FROM cards WHERE workspace_id = $1 AND number = $2 AND deleted_at IS NULL",
                )
                .bind(workspace_id)
                .bind(number)
                .fetch_optional(&s.db)
                .await?;
                let (other,) = other.ok_or_else(|| bad("the issue to link was not found"))?;
                if other != card_id {
                    sqlx::query(
                        "INSERT INTO card_links (id, source_card_id, target_card_id, link_type, created_by)
                         VALUES ($1,$2,$3,$4,$5) ON CONFLICT DO NOTHING",
                    )
                    .bind(Uuid::new_v4())
                    .bind(card_id)
                    .bind(other)
                    .bind(kind)
                    .bind(creator)
                    .execute(&s.db)
                    .await?;
                }
            }
            "log_action" => {
                let line: String = cfg["message"]
                    .as_str()
                    .unwrap_or_default()
                    .chars()
                    .filter(|c| !c.is_control() || *c == '\n')
                    .take(500)
                    .collect();
                // The log of one run is capped, so a loop cannot fill the table.
                sqlx::query(
                    "UPDATE automation_runs SET log = left(coalesce(log, '') || $2 || E'\n', 4000) WHERE id = $1",
                )
                .bind(run_id)
                .bind(line)
                .execute(&s.db)
                .await?;
            }
            "set_field" => {
                let card_id = need_card()?;
                let field = cfg["field"]
                    .as_str()
                    .ok_or_else(|| bad("set_field needs `field`"))?;
                let mut value = cfg.get("value").cloned().unwrap_or(Value::Null);
                // "Add" and "remove" change a list (labels, people) instead of replacing it.
                if let Some(mode @ ("add" | "remove")) = cfg["mode"].as_str() {
                    let (cur,): (SqlJson<Value>,) =
                        sqlx::query_as("SELECT data FROM cards WHERE id = $1")
                            .bind(card_id)
                            .fetch_one(&s.db)
                            .await?;
                    value = changed_list(cur.0.get(field), &value, mode == "add");
                }
                let mut patch = Map::new();
                patch.insert(field.to_owned(), value);
                update_card_data(s, card_id, &scope, patch, None, true, next).await?;
            }
            "set_stage" => {
                let card_id = need_card()?;
                let stage = cfg["stage_id"]
                    .as_str()
                    .and_then(|x| Uuid::parse_str(x).ok())
                    .ok_or_else(|| bad("set_stage needs `stage_id`"))?;
                let list: Option<(Uuid,)> =
                    sqlx::query_as("SELECT list_id FROM list_stages WHERE id = $1")
                        .bind(stage)
                        .fetch_optional(&s.db)
                        .await?;
                let list = list.ok_or(ApiError::NotFound)?.0;
                let in_list: Option<(Uuid,)> = sqlx::query_as(
                    "SELECT list_id FROM card_lists WHERE card_id = $1 AND list_id = $2",
                )
                .bind(card_id)
                .bind(list)
                .fetch_optional(&s.db)
                .await?;
                if in_list.is_none() {
                    return Err(bad("card is not in the list of that stage"));
                }
                set_card_stage(s, card_id, list, &scope, stage, None, None, next).await?;
            }
            "change_assignee" => {
                let card_id = need_card()?;
                let f: Option<(String,)> = sqlx::query_as("SELECT f.slug FROM fields f JOIN cards c ON c.id = $1 AND (f.card_type_id = c.card_type_id OR f.card_type_id IS NULL) WHERE f.workspace_id = $2 AND f.is_assignee AND f.deleted_at IS NULL LIMIT 1").bind(card_id).bind(workspace_id).fetch_optional(&s.db).await?;
                let slug = f.ok_or_else(|| bad("card type has no assignee field"))?.0;
                let (cur,): (SqlJson<Value>,) =
                    sqlx::query_as("SELECT data FROM cards WHERE id = $1")
                        .bind(card_id)
                        .fetch_one(&s.db)
                        .await?;
                let mut users = ids_of(cur.0.get(&slug).unwrap_or(&Value::Null));
                // "Unassigned": everyone is taken off before anyone is added.
                if cfg["clear"] == json!(true) {
                    users.clear();
                }
                let remove = people(s, card_id, &ctx, &slug, &cfg["remove"]).await?;
                users.retain(|u| !remove.contains(u));
                for a in people(s, card_id, &ctx, &slug, &cfg["add"]).await? {
                    if !users.contains(&a) {
                        users.push(a);
                    }
                }
                let mut patch = Map::new();
                patch.insert(
                    slug,
                    if users.is_empty() {
                        Value::Null
                    } else {
                        json!(users)
                    },
                );
                update_card_data(s, card_id, &scope, patch, None, true, next).await?;
            }
            "create_comment" => {
                let card_id = need_card()?;
                let content = cfg
                    .get("content")
                    .cloned()
                    .filter(|c| c.is_string() || c.is_object())
                    .ok_or_else(|| bad("create_comment needs `content`"))?;
                let aid = Uuid::new_v4();
                sqlx::query("INSERT INTO card_activities (id, card_id, type, content, created_by_type) VALUES ($1,$2,'comment',$3,'system')")
                    .bind(aid).bind(card_id).bind(SqlJson(json!({"content": content}))).execute(&s.db).await?;
                crate::routes::activities::publish_changed(s, card_id);
                emit(
                    s,
                    Event::CommentCreated {
                        card_id,
                        workspace_id,
                        activity_id: aid,
                        actor: None,
                        mentions: vec![],
                        depth: next,
                    },
                );
            }
            "create_card" | "create_sub_card" => {
                let data = cfg
                    .get("data")
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                let card_type_id = cfg
                    .get("card_type_id")
                    .and_then(Value::as_str)
                    .and_then(|x| Uuid::parse_str(x).ok());
                let stage_id = cfg
                    .get("stage_id")
                    .and_then(Value::as_str)
                    .and_then(|x| Uuid::parse_str(x).ok());
                let (list, parent) = if action == "create_card" {
                    (
                        cfg["list_id"]
                            .as_str()
                            .and_then(|x| Uuid::parse_str(x).ok())
                            .ok_or_else(|| bad("create_card needs `list_id`"))?,
                        None,
                    )
                } else {
                    let card_id = need_card()?;
                    let l: Option<(Uuid,)> = sqlx::query_as("SELECT list_id FROM card_lists WHERE card_id = $1 ORDER BY created_at LIMIT 1").bind(card_id).fetch_optional(&s.db).await?;
                    (l.ok_or_else(|| bad("card is in no list"))?.0, Some(card_id))
                };
                // The target list must belong to the same workspace and be reachable by the automation owner.
                let l: Option<(Uuid,)> = sqlx::query_as(
                    "SELECT workspace_id FROM lists WHERE id = $1 AND deleted_at IS NULL",
                )
                .bind(list)
                .fetch_optional(&s.db)
                .await?;
                if l.map(|x| x.0) != Some(workspace_id) {
                    return Err(ApiError::NotFound);
                }
                crate::security::authz::require_list_role(&s.db, creator, list, Role::Member)
                    .await
                    .map_err(|_| bad("automation owner cannot write to that list"))?;
                create_card_in_list(
                    s,
                    list,
                    &scope,
                    CreateCardBody {
                        card_type_id,
                        data,
                        stage_id,
                        parent_id: parent,
                    },
                    None,
                    true,
                    next,
                )
                .await?;
            }
            "send_webhook" => {
                let url = raw["url"]
                    .as_str()
                    .ok_or_else(|| bad("send_webhook needs `url`"))?; // the URL itself is never templated
                let method = match cfg["method"]
                    .as_str()
                    .unwrap_or("POST")
                    .to_ascii_uppercase()
                    .as_str()
                {
                    "GET" => reqwest::Method::GET,
                    "POST" => reqwest::Method::POST,
                    "PUT" => reqwest::Method::PUT,
                    "PATCH" => reqwest::Method::PATCH,
                    "DELETE" => reqwest::Method::DELETE,
                    _ => {
                        return Err(bad(
                            "send_webhook `method` must be GET, POST, PUT, PATCH or DELETE",
                        ))
                    }
                };
                // What is sent: the issue as JSON (`issue`), the event envelope with the whole
                // trigger (`automation`, the default of rules made before the choice existed), or
                // text of one's own with placeholders (`custom`, which `raw` used to mean).
                let mode = cfg["mode"]
                    .as_str()
                    .unwrap_or(if raw["raw"] == json!(true) {
                        "custom"
                    } else {
                        "automation"
                    });
                let body: Option<Vec<u8>> = if matches!(
                    method,
                    reqwest::Method::GET | reqwest::Method::DELETE
                ) {
                    None
                } else {
                    let bytes = match mode {
                        "issue" => serde_json::to_vec(&substitute(&json!("{{issue}}"), &ctx)),
                        "custom" => match cfg.get("body") {
                            Some(Value::String(t)) => Ok(t.clone().into_bytes()),
                            Some(b) if !b.is_null() => serde_json::to_vec(b),
                            _ => Ok(Vec::new()),
                        },
                        _ => {
                            let payload = match cfg.get("body") {
                                Some(b) if !b.is_null() => b.clone(),
                                _ => json!({"automation": automation, "trigger": ctx}),
                            };
                            serde_json::to_vec(
                                &json!({"event": "automation.run", "run_id": run_id, "data": payload}),
                            )
                        }
                    }
                    .map_err(|e| ApiError::Internal(Box::new(e)))?;
                    if bytes.len() > 256 * 1024 {
                        return Err(bad("webhook payload too large"));
                    }
                    Some(bytes)
                };
                let mut headers: Vec<(String, String)> = vec![
                    ("x-work-event".into(), "automation.run".into()),
                    ("x-work-delivery".into(), run_id.to_string()),
                ];
                if let Some(b) = &body {
                    headers.push((
                        "x-work-signature".into(),
                        sign(&signing_key(&s.config.jwt_secret, automation), b),
                    ));
                }
                headers.extend(custom_headers(&cfg)?);
                let delivery = crate::security::ssrf::Delivery {
                    url,
                    method,
                    body,
                    headers,
                    allow_http: s.config.webhook_allow_http,
                    allow_private: s.config.webhook_allow_private,
                };
                if cfg["wait"] == json!(false) {
                    // Like Jira's choice not to wait for the answer: the rule goes on, and what the
                    // target says is not looked at.
                    let url = url.to_owned();
                    let delivery = (
                        delivery.method,
                        delivery.body,
                        delivery.headers,
                        delivery.allow_http,
                        delivery.allow_private,
                    );
                    tokio::spawn(async move {
                        let (method, body, headers, allow_http, allow_private) = delivery;
                        let r = crate::security::ssrf::deliver(crate::security::ssrf::Delivery {
                            url: &url,
                            method,
                            body,
                            headers,
                            allow_http,
                            allow_private,
                        })
                        .await;
                        if let Err(e) = r {
                            tracing::debug!("webhook without waiting failed: {e}");
                        }
                    });
                } else {
                    let answer = crate::security::ssrf::deliver(delivery)
                        .await
                        .map_err(|e| bad(e.to_string()))?;
                    // The answer is there for the steps after this one: {{webhookResponse.status}}.
                    let parsed = serde_json::from_str::<Value>(&answer.body).ok();
                    ctx["webhookResponse"] = json!({
                        "status": answer.status,
                        "body": answer.body,
                        "json": parsed,
                    });
                    sqlx::query(
                        "UPDATE automation_runs SET log = left(coalesce(log, '') || $2 || E'\n', 4000) WHERE id = $1",
                    )
                    .bind(run_id)
                    .bind(format!("webhook answered HTTP {}", answer.status))
                    .execute(&s.db)
                    .await?;
                    if !(200..300).contains(&answer.status) {
                        return Err(bad(format!(
                            "webhook target answered HTTP {}",
                            answer.status
                        )));
                    }
                }
            }
            "send_email" => {
                if !crate::services::mailer::enabled(s) {
                    return Err(bad("e-mail is not configured on this instance"));
                }
                if !s.email_limiter.check(&automation.to_string()).await {
                    return Err(bad(
                        "this automation sent too many e-mails in the last hour",
                    ));
                }
                let to = cfg["to"]
                    .as_str()
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .ok_or_else(|| bad("send_email needs `to`"))?;
                // "The assignee", "the reporter" and "whoever did it" are looked up for this run.
                let recipients = if to.starts_with('$') {
                    let card_id = need_card()?;
                    let f: Option<(String,)> = sqlx::query_as("SELECT f.slug FROM fields f JOIN cards c ON c.id = $1 AND (f.card_type_id = c.card_type_id OR f.card_type_id IS NULL) WHERE f.workspace_id = $2 AND f.is_assignee AND f.deleted_at IS NULL LIMIT 1").bind(card_id).bind(workspace_id).fetch_optional(&s.db).await?;
                    let slug = f.map(|x| x.0).unwrap_or_default();
                    people(s, card_id, &ctx, &slug, &json!(to)).await?
                } else {
                    vec![to.to_owned()]
                };
                if recipients.is_empty() {
                    return Err(bad("send_email: there is nobody to send it to"));
                }
                let mut addresses = Vec::new();
                for to in &recipients {
                    // Recipients: a member of this project (by id or e-mail), or anyone if the operator allows it.
                    let member: Option<(String,)> = sqlx::query_as(
                        "SELECT u.email::text FROM users u JOIN project_members m ON m.user_id = u.id AND m.project_id = $1
                         WHERE u.deleted_at IS NULL AND (u.id::text = $2 OR u.email = $2)",
                    )
                    .bind(project.0)
                    .bind(to)
                    .fetch_optional(&s.db)
                    .await?;
                    addresses.push(match member {
                        Some((email,)) => email,
                        None if s.config.allow_external_email
                            && to.contains('@')
                            && !to.contains(char::is_whitespace) =>
                        {
                            to.to_owned()
                        }
                        None => return Err(bad("recipient is not a member of this project")),
                    });
                }
                let subject: String = cfg["subject"]
                    .as_str()
                    .unwrap_or("Notification from work")
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(200)
                    .collect();
                let text = cfg["body"].as_str().unwrap_or_default();
                if text.chars().count() > 20_000 {
                    return Err(bad("email body too long"));
                }
                let mut html = plain_text_to_html(text);
                if let Some(card) = card_id {
                    let url = crate::services::notify::card_url(s, workspace_id, *card);
                    html.push_str(&format!(
                        "<p><a href=\"{}\">Open in work</a></p>",
                        crate::services::mailer::escape_html(&url)
                    ));
                }
                for address in addresses {
                    crate::services::mailer::send(s, address, subject.clone(), html.clone());
                }
            }
            "delete_issue" => {
                let card_id = need_card()?;
                if crate::routes::cards::delete_card_tree(s, card_id).await? {
                    emit(
                        s,
                        Event::CardChanged {
                            card_id,
                            workspace_id,
                            kind: "card_deleted",
                            detail: Value::Null,
                            actor: Some(creator),
                            depth: next,
                        },
                    );
                }
            }
            "manage_watchers" => {
                let card_id = need_card()?;
                let f: Option<(String,)> = sqlx::query_as("SELECT f.slug FROM fields f JOIN cards c ON c.id = $1 AND (f.card_type_id = c.card_type_id OR f.card_type_id IS NULL) WHERE f.workspace_id = $2 AND f.is_assignee AND f.deleted_at IS NULL LIMIT 1").bind(card_id).bind(workspace_id).fetch_optional(&s.db).await?;
                let slug = f.map(|x| x.0).unwrap_or_default();
                for who in people(s, card_id, &ctx, &slug, &cfg["remove"]).await? {
                    sqlx::query("DELETE FROM watchers WHERE resource_type = 'card' AND resource_id = $1 AND user_id::text = $2")
                        .bind(card_id)
                        .bind(who)
                        .execute(&s.db)
                        .await?;
                }
                for who in people(s, card_id, &ctx, &slug, &cfg["add"]).await? {
                    // Only a member of the project can watch: a watcher is told about the issue.
                    let member: Option<(Uuid,)> = sqlx::query_as("SELECT user_id FROM project_members WHERE project_id = $1 AND user_id::text = $2")
                        .bind(project.0)
                        .bind(&who)
                        .fetch_optional(&s.db)
                        .await?;
                    let (user,) =
                        member.ok_or_else(|| bad("watcher is not a member of this project"))?;
                    sqlx::query("INSERT INTO watchers (id, user_id, resource_type, resource_id) VALUES ($1,$2,'card',$3) ON CONFLICT DO NOTHING")
                        .bind(Uuid::new_v4())
                        .bind(user)
                        .bind(card_id)
                        .execute(&s.db)
                        .await?;
                }
            }
            "log_work" => {
                let card_id = need_card()?;
                let minutes = cfg["minutes"]
                    .as_i64()
                    .and_then(|m| i32::try_from(m).ok())
                    .ok_or_else(|| bad("log_work needs `minutes`"))?;
                let comment = cfg["comment"].as_str().unwrap_or_default();
                crate::routes::time_tracking::log_work(
                    s,
                    card_id,
                    creator,
                    minutes,
                    chrono::Utc::now().date_naive(),
                    &comment.chars().take(1000).collect::<String>(),
                    None,
                )
                .await?;
                crate::routes::activities::publish_changed(s, card_id);
            }
            other => return Err(bad(format!("unknown action {other}"))),
        }
    }
    Ok(None)
}

/// The people a step names: ids, and `$reporter`, `$assignee` or `$initiator`, looked up now.
async fn people(
    s: &AppState,
    card: Uuid,
    ctx: &Value,
    assignee_slug: &str,
    named: &Value,
) -> Result<Vec<String>, sqlx::Error> {
    let mut out = Vec::new();
    for who in ids_of(named) {
        match who.as_str() {
            "$initiator" => out.extend(ctx["actor"]["id"].as_str().map(str::to_owned)),
            "$reporter" => {
                let r: Option<(Option<String>,)> =
                    sqlx::query_as("SELECT created_by::text FROM cards WHERE id = $1")
                        .bind(card)
                        .fetch_optional(&s.db)
                        .await?;
                out.extend(r.and_then(|x| x.0));
            }
            "$assignee" => {
                let r: Option<(SqlJson<Value>,)> =
                    sqlx::query_as("SELECT data FROM cards WHERE id = $1")
                        .bind(card)
                        .fetch_optional(&s.db)
                        .await?;
                if let Some((SqlJson(d),)) = r {
                    out.extend(ids_of(d.get(assignee_slug).unwrap_or(&Value::Null)));
                }
            }
            _ => out.push(who),
        }
    }
    Ok(out)
}

/// A list field with `value` added to it or taken out of it.
fn changed_list(current: Option<&Value>, value: &Value, add: bool) -> Value {
    let list = |v: &Value| match v {
        Value::Null => vec![],
        Value::Array(a) => a.clone(),
        other => vec![other.clone()],
    };
    let mut out = list(current.unwrap_or(&Value::Null));
    for v in list(value) {
        if !add {
            out.retain(|x| x != &v);
        } else if !out.contains(&v) {
            out.push(v);
        }
    }
    if out.is_empty() {
        Value::Null
    } else {
        Value::Array(out)
    }
}

/// The condition that keeps a run of conditions from passing, if any. All of them have to hold,
/// or, when the first says `match: "any"`, one of them.
fn unmet_condition<'a>(run: &'a [Value], data: &Value, stage: Option<&str>) -> Option<&'a Value> {
    let met = |c: &&Value| condition_met(c, data, stage);
    if run.first().is_some_and(|c| c["match"] == "any") {
        if run.iter().any(|c| met(&c)) {
            None
        } else {
            run.first()
        }
    } else {
        run.iter().find(|c| !met(c))
    }
}

/// The text of a value, as a comparison sees it: strings as they are, numbers and booleans written
/// out, lists joined by commas, nothing as the empty text.
fn plain(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().map(plain).collect::<Vec<_>>().join(","),
        Value::Object(_) => v.to_string(),
        other => other.to_string(),
    }
}

/// An "if" step: does the card satisfy `field` `operator` `value`? `field` is a field slug, or
/// `stage` (then `value` is a stage id). Texts compare without regard to case; `greater` and
/// `less` compare numbers (and ISO dates, which sort as text). An unknown operator never matches.
pub(crate) fn condition_met(cfg: &Value, data: &Value, stage: Option<&str>) -> bool {
    let field = cfg["field"].as_str().unwrap_or_default();
    let actual = if field == "stage" {
        stage.unwrap_or_default().to_owned()
    } else {
        plain(&data[field])
    };
    let wanted = plain(&cfg["value"]);
    let (a, w) = (actual.to_lowercase(), wanted.to_lowercase());
    // A list matches when it holds the wanted entry.
    let holds = |x: &str| a.split(',').any(|p| p.trim() == x.trim()) || a.contains(x);
    // "Is one of" compares whole entries: "end" is not in "frontend".
    let listed = || {
        a.split(',').any(|x| {
            w.split(',')
                .any(|y| !x.trim().is_empty() && x.trim() == y.trim())
        })
    };
    match cfg["operator"].as_str().unwrap_or("equals") {
        "one_of" => listed(),
        "not_one_of" => !listed(),
        "equals" => a == w || (a.contains(',') && holds(&w)),
        "not_equals" => !(a == w || (a.contains(',') && holds(&w))),
        "contains" => !w.is_empty() && a.contains(&w),
        "not_contains" => w.is_empty() || !a.contains(&w),
        "is_empty" => a.trim().is_empty(),
        "is_not_empty" => !a.trim().is_empty(),
        op @ ("greater" | "less") => match (actual.parse::<f64>(), wanted.parse::<f64>()) {
            (Ok(x), Ok(y)) => (op == "greater" && x > y) || (op == "less" && x < y),
            _ => !actual.is_empty() && ((op == "greater" && a > w) || (op == "less" && a < w)),
        },
        _ => false,
    }
}

fn describe_condition(cfg: &Value) -> String {
    format!(
        "{} {} {}",
        cfg["field"].as_str().unwrap_or("?"),
        cfg["operator"].as_str().unwrap_or("equals"),
        plain(&cfg["value"])
    )
    .chars()
    .take(200)
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_are_lookups_not_expressions() {
        let t = json!({"card": {"data": {"title": "Fix it"}}, "newValue": ["u1"], "type": "x"});
        assert_eq!(
            substitute(&json!("Re: {{trigger.card.data.title}}!"), &t),
            json!("Re: Fix it!")
        );
        assert_eq!(
            substitute(&json!("{{trigger.newValue}}"), &t),
            json!(["u1"])
        ); // type preserved
        assert_eq!(
            substitute(&json!("{{trigger.missing.path}}"), &t),
            Value::Null
        );
        // The short form for the issue, and the whole issue as an object.
        let i = json!({"issue": {"key": "W-1", "status": {"name": "Done"}}});
        assert_eq!(
            substitute(&json!("{{issue.key}} is {{issue.status.name}}"), &i),
            json!("W-1 is Done")
        );
        assert_eq!(substitute(&json!("{{issue}}"), &i), i["issue"]);
        // Anything that looks like code is just text.
        assert_eq!(
            substitute(&json!("{{constructor.constructor('x')()}}"), &t),
            json!("{{constructor.constructor('x')()}}")
        );
        assert_eq!(
            substitute(&json!("{{trigger.card.data.title"), &t),
            json!("{{trigger.card.data.title")
        );
        assert_eq!(
            substitute(&json!({"a": ["{{trigger.type}}", 5]}), &t),
            json!({"a": ["x", 5]})
        );
    }

    #[test]
    fn web_request_headers_are_checked() {
        let ok = custom_headers(&json!({"headers": [
            {"name": "Authorization", "value": "Bearer abc"},
            {"name": "", "value": "skipped"},
        ]}))
        .unwrap();
        assert_eq!(
            ok,
            vec![("authorization".to_string(), "Bearer abc".to_string())]
        );
        for bad_name in ["Host", "X-Work-Signature", "bad name", "Content-Length"] {
            assert!(
                custom_headers(&json!({"headers": [{"name": bad_name, "value": "x"}]})).is_err(),
                "{bad_name}"
            );
        }
        assert!(custom_headers(&json!({"headers": [{"name": "X-A", "value": "a\nb"}]})).is_err());
    }

    #[test]
    fn the_answer_of_a_web_request_can_be_used_later() {
        let ctx = json!({"webhookResponse": {"status": 201, "json": {"id": 7}}});
        assert_eq!(
            substitute(&json!("{{webhookResponse.status}}"), &ctx),
            json!(201)
        );
        assert_eq!(
            substitute(&json!("id {{webhookResponse.json.id}}"), &ctx),
            json!("id 7")
        );
    }

    #[test]
    fn rules_react_to_rules_only_when_allowed() {
        assert!(may_start(&json!({}), 0));
        assert!(!may_start(&json!({}), 1));
        assert!(may_start(&json!({"allow_rule_trigger": true}), 2));
    }

    #[test]
    fn one_of_any_of_and_list_changes() {
        let data = json!({"labels": ["frontend", "urgent"], "p": "Low"});
        let c = |f: &str, op: &str, v: Value| json!({"field": f, "operator": op, "value": v});
        assert!(condition_met(
            &c("p", "one_of", json!(["High", "low"])),
            &data,
            None
        ));
        assert!(!condition_met(
            &c("labels", "one_of", json!(["end"])),
            &data,
            None
        ));
        assert!(condition_met(
            &c("p", "not_one_of", json!(["High"])),
            &data,
            None
        ));

        let mut first = c("p", "equals", json!("High"));
        let second = c("p", "equals", json!("Low"));
        assert!(unmet_condition(&[first.clone(), second.clone()], &data, None).is_some());
        first["match"] = json!("any");
        assert!(unmet_condition(&[first, second], &data, None).is_none());

        let have = json!(["a"]);
        assert_eq!(
            changed_list(Some(&have), &json!("b"), true),
            json!(["a", "b"])
        );
        assert_eq!(changed_list(Some(&have), &json!(["a"]), false), Value::Null);
    }

    #[test]
    fn conditions_compare_fields_and_stage() {
        let data = json!({"priority": "High", "points": 5, "labels": ["bug", "ui"], "due": "2026-12-20", "note": ""});
        let c = |f: &str, op: &str, v: Value| {
            condition_met(
                &json!({"field": f, "operator": op, "value": v}),
                &data,
                Some("st-1"),
            )
        };
        assert!(c("priority", "equals", json!("high")));
        assert!(c("priority", "not_equals", json!("low")));
        assert!(c("labels", "equals", json!("bug")));
        assert!(c("labels", "contains", json!("ui")));
        assert!(c("points", "greater", json!(3)));
        assert!(!c("points", "less", json!(3)));
        assert!(c("due", "less", json!("2026-12-31")));
        assert!(c("note", "is_empty", json!(null)));
        assert!(c("priority", "is_not_empty", json!(null)));
        assert!(c("stage", "equals", json!("st-1")));
        assert!(!c("stage", "equals", json!("st-2")));
        assert!(!c("priority", "nonsense", json!("high")));
    }

    #[test]
    fn trigger_matching() {
        let ev = json!({"field": "status", "oldValue": "a", "newValue": "b"});
        assert!(trigger_matches("field_updated", &json!({}), &ev));
        assert!(trigger_matches(
            "field_updated",
            &json!({"field": "status", "to": "b"}),
            &ev
        ));
        assert!(!trigger_matches(
            "field_updated",
            &json!({"field": "other"}),
            &ev
        ));
        assert!(!trigger_matches(
            "field_updated",
            &json!({"from": "z"}),
            &ev
        ));
        let st = json!({"oldValue": "s1", "newValue": "s2"});
        assert!(trigger_matches(
            "stage_changed",
            &json!({"to": ["s2", "s3"]}),
            &st
        ));
        assert!(!trigger_matches(
            "stage_changed",
            &json!({"to": ["s9"]}),
            &st
        ));
        let asg = json!({"oldValue": ["u1"], "newValue": ["u1", "u2"]});
        assert!(trigger_matches(
            "assignee_added",
            &json!({"user_id": "u2"}),
            &asg
        ));
        assert!(!trigger_matches(
            "assignee_added",
            &json!({"user_id": "u1"}),
            &asg
        ));
        assert!(!trigger_matches("assignee_removed", &json!({}), &asg));
    }
}
