//! Operations (Jira Service Management's, formerly Opsgenie): alerts, on-call schedules,
//! escalations and incidents of a workspace.
//!
//! An alert comes from an integration (the Opsgenie-compatible API or mail) or a person. A repeat
//! of an open alert with the same alias only counts up. A new alert runs its escalation policy:
//! step by step, after each step's delay, the step's target (a person, whoever is on call in a
//! schedule, or a team) is notified, until someone acknowledges or closes the alert. The run may
//! repeat. `tick` advances escalations and wakes snoozed alerts; any number of instances may run
//! it, rows are claimed with `FOR UPDATE SKIP LOCKED`.

pub mod oncall;

use std::time::Duration as StdDuration;

use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use sqlx::types::Json as SqlJson;
use uuid::Uuid;

use crate::{
    error::{ApiError, ApiResult},
    security::authz::{require_membership, Role},
    services::{
        integrations::notify_slack,
        mailer::{self, escape_html},
    },
    state::AppState,
};

pub const PRIORITIES: [&str; 5] = ["P1", "P2", "P3", "P4", "P5"];

/// The caller's role in the workspace's project. Members with limited access (who see only what
/// they were given) have no part in operations.
pub async fn ops_access(
    s: &AppState,
    user_id: Uuid,
    workspace_id: Uuid,
    min: Role,
) -> ApiResult<Role> {
    let row: Option<(Uuid,)> = sqlx::query_as("SELECT project_id FROM workspaces WHERE id = $1")
        .bind(workspace_id)
        .fetch_optional(&s.db)
        .await?;
    let (project_id,) = row.ok_or(ApiError::NotFound)?;
    let (role, restricted) = require_membership(&s.db, user_id, project_id, Role::Viewer).await?;
    if restricted {
        return Err(ApiError::NotFound);
    }
    if role < min {
        return Err(ApiError::Forbidden);
    }
    Ok(role)
}

/// The workspace a row of an ops table belongs to, checked against the caller's role.
/// `table` is always a constant of our own code.
pub async fn ops_scoped(
    s: &AppState,
    user_id: Uuid,
    table: &'static str,
    id: Uuid,
    min: Role,
) -> ApiResult<Uuid> {
    let sql = format!("SELECT workspace_id FROM {table} WHERE id = $1");
    let row: Option<(Uuid,)> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(&s.db)
        .await?;
    let (workspace_id,) = row.ok_or(ApiError::NotFound)?;
    ops_access(s, user_id, workspace_id, min).await?;
    Ok(workspace_id)
}

/// Are these users members of the workspace's project (and not limited)? Ops never points at
/// anybody else.
pub async fn check_people(s: &AppState, workspace_id: Uuid, users: &[Uuid]) -> ApiResult<()> {
    if users.is_empty() {
        return Ok(());
    }
    let (n,): (i64,) = sqlx::query_as(
        "SELECT count(DISTINCT m.user_id) FROM project_members m JOIN workspaces w ON w.project_id = m.project_id
          WHERE w.id = $1 AND m.user_id = ANY($2) AND NOT m.restricted",
    )
    .bind(workspace_id)
    .bind(users)
    .fetch_one(&s.db)
    .await?;
    let mut distinct = users.to_vec();
    distinct.sort();
    distinct.dedup();
    if n as usize != distinct.len() {
        return Err(ApiError::BadRequest(
            "everyone named must be a member of the project".into(),
        ));
    }
    Ok(())
}

// ---- on call --------------------------------------------------------------------------------

/// id, start, end, turn length, participants.
type RotationRow = (Uuid, DateTime<Utc>, Option<DateTime<Utc>>, i32, Vec<Uuid>);

pub async fn schedule_parts(
    s: &AppState,
    schedule_id: Uuid,
) -> Result<(Vec<oncall::Rotation>, Vec<oncall::Override>), sqlx::Error> {
    let rotations: Vec<RotationRow> = sqlx::query_as(
        "SELECT id, starts_at, ends_at, length_minutes, participants FROM ops_rotations
              WHERE schedule_id = $1 ORDER BY sort_order, created_at",
    )
    .bind(schedule_id)
    .fetch_all(&s.db)
    .await?;
    let overrides: Vec<(Uuid, DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT user_id, starts_at, ends_at FROM ops_overrides WHERE schedule_id = $1 ORDER BY starts_at",
    )
    .bind(schedule_id)
    .fetch_all(&s.db)
    .await?;
    Ok((
        rotations
            .into_iter()
            .map(
                |(_, starts_at, ends_at, len, participants)| oncall::Rotation {
                    starts_at,
                    ends_at,
                    length_minutes: i64::from(len),
                    participants,
                },
            )
            .collect(),
        overrides
            .into_iter()
            .map(|(user_id, starts_at, ends_at)| oncall::Override {
                user_id,
                starts_at,
                ends_at,
            })
            .collect(),
    ))
}

pub async fn on_call_now(s: &AppState, schedule_id: Uuid) -> Result<Vec<Uuid>, sqlx::Error> {
    let (r, o) = schedule_parts(s, schedule_id).await?;
    Ok(oncall::on_call_at(&r, &o, Utc::now()))
}

/// The people a target stands for right now.
async fn resolve_target(
    s: &AppState,
    workspace_id: Uuid,
    kind: &str,
    id: Uuid,
) -> Result<Vec<Uuid>, sqlx::Error> {
    match kind {
        "user" => Ok(vec![id]),
        "schedule" => {
            let ok: Option<(Uuid,)> =
                sqlx::query_as("SELECT id FROM ops_schedules WHERE id = $1 AND workspace_id = $2")
                    .bind(id)
                    .bind(workspace_id)
                    .fetch_optional(&s.db)
                    .await?;
            match ok {
                Some(_) => on_call_now(s, id).await,
                None => Ok(vec![]),
            }
        }
        "team" => {
            let rows: Vec<(Uuid,)> = sqlx::query_as(
                "SELECT m.user_id FROM ops_team_members m JOIN ops_teams t ON t.id = m.team_id
                  WHERE t.id = $1 AND t.workspace_id = $2",
            )
            .bind(id)
            .bind(workspace_id)
            .fetch_all(&s.db)
            .await?;
            Ok(rows.into_iter().map(|r| r.0).collect())
        }
        _ => Ok(vec![]),
    }
}

// ---- notifying --------------------------------------------------------------------------------

async fn workspace_key(s: &AppState, workspace_id: Uuid) -> Result<String, sqlx::Error> {
    let (k,): (String,) = sqlx::query_as("SELECT key_prefix FROM workspaces WHERE id = $1")
        .bind(workspace_id)
        .fetch_one(&s.db)
        .await?;
    Ok(k)
}

pub async fn alert_url(
    s: &AppState,
    workspace_id: Uuid,
    number: i32,
) -> Result<String, sqlx::Error> {
    Ok(format!(
        "{}/software/projects/{}/operations/alerts/{number}",
        s.config.frontend_url,
        workspace_key(s, workspace_id).await?
    ))
}

pub async fn incident_url(
    s: &AppState,
    workspace_id: Uuid,
    number: i32,
) -> Result<String, sqlx::Error> {
    Ok(format!(
        "{}/software/projects/{}/operations/incidents/{number}",
        s.config.frontend_url,
        workspace_key(s, workspace_id).await?
    ))
}

/// Pages a person: in the app (live), by e-mail and on Slack. Unlike other notifications, the
/// e-mail goes out unless they switched e-mail off: being on call means being reachable.
pub async fn page(
    s: &AppState,
    user: Uuid,
    workspace_id: Uuid,
    kind: &'static str,
    resource: (&'static str, Uuid),
    message: &str,
    url: &str,
) {
    let result: Result<(), sqlx::Error> = async {
        let prefs: Vec<(String, bool)> = sqlx::query_as(
            "SELECT channel, enabled FROM notification_preferences WHERE user_id = $1",
        )
        .bind(user)
        .fetch_all(&s.db)
        .await?;
        let wants = |c: &str| prefs.iter().find(|p| p.0 == c).is_none_or(|p| p.1);
        let message: String = message.chars().take(1000).collect();
        if wants("in_app") {
            let id = Uuid::new_v4();
            let (created_at,): (DateTime<Utc>,) = sqlx::query_as(
                "INSERT INTO notifications (id, recipient_id, workspace_id, type, message, related_resource_type, related_resource_id, color)
                 VALUES ($1,$2,$3,$4,$5,$6,$7,'red') RETURNING created_at",
            )
            .bind(id)
            .bind(user)
            .bind(workspace_id)
            .bind(kind)
            .bind(&message)
            .bind(resource.0)
            .bind(resource.1)
            .fetch_one(&s.db)
            .await?;
            s.hub.publish(
                user,
                json!({
                    "type": "notification", "id": id, "kind": kind, "message": message,
                    "workspace_id": workspace_id, "resource_type": resource.0, "resource_id": resource.1,
                    "url": url, "created_at": created_at,
                })
                .to_string(),
            );
        }
        if mailer::enabled(s) && wants("email") {
            let to: Option<(String,)> =
                sqlx::query_as("SELECT email::text FROM users WHERE id = $1 AND deleted_at IS NULL")
                    .bind(user)
                    .fetch_optional(&s.db)
                    .await?;
            if let Some((email,)) = to {
                let html = format!(
                    "<p><strong>{}</strong></p><p><a href=\"{}\">Open in work</a></p>",
                    escape_html(&message),
                    escape_html(url)
                );
                mailer::send(s, email, message.clone(), html);
            }
        }
        notify_slack(s, user, &message, url).await;
        Ok(())
    }
    .await;
    if let Err(e) = result {
        tracing::warn!(error = %e, %user, "ops notification failed");
    }
}

// ---- alerts -----------------------------------------------------------------------------------

pub struct NewAlert {
    pub workspace_id: Uuid,
    pub message: String,
    pub alias: Option<String>,
    pub description: String,
    pub priority: Option<String>,
    pub source: String,
    pub entity: String,
    pub tags: Vec<String>,
    pub details: serde_json::Map<String, Value>,
    pub integration_id: Option<Uuid>,
    pub team_id: Option<Uuid>,
    pub escalation_id: Option<Uuid>,
    pub actor: Option<Uuid>,
    pub note: Option<String>,
}

fn cut(s: &str, max: usize) -> String {
    s.trim().chars().take(max).collect()
}

pub fn valid_priority(p: &str) -> bool {
    PRIORITIES.contains(&p)
}

pub async fn log(
    s: &AppState,
    alert: Uuid,
    kind: &str,
    message: &str,
    actor: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO ops_alert_log (id, alert_id, kind, message, actor_id) VALUES ($1,$2,$3,$4,$5)",
    )
    .bind(Uuid::new_v4())
    .bind(alert)
    .bind(kind)
    .bind(cut(message, 5000))
    .bind(actor)
    .execute(&s.db)
    .await?;
    sqlx::query("UPDATE ops_alerts SET updated_at = now() WHERE id = $1")
        .bind(alert)
        .execute(&s.db)
        .await?;
    publish(s, alert).await;
    Ok(())
}

/// Live update for open alert lists of the workspace.
async fn publish(s: &AppState, alert: Uuid) {
    let row: Option<(Uuid,)> = sqlx::query_as("SELECT workspace_id FROM ops_alerts WHERE id = $1")
        .bind(alert)
        .fetch_optional(&s.db)
        .await
        .ok()
        .flatten();
    if let Some((ws,)) = row {
        s.hub
            .publish(ops_room(ws), json!({"t": "alert", "id": alert}).to_string());
    }
}

/// The realtime room of a workspace's operations (alert lists refresh from it).
pub fn ops_room(workspace_id: Uuid) -> Uuid {
    // Derived like the other rooms, so every instance agrees on it without storing anything.
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(format!("ops:{workspace_id}").as_bytes());
    Uuid::from_slice(&digest[..16]).expect("16 bytes")
}

/// Raises an alert, or counts up the open one with the same alias. Returns the alert and whether
/// it is new.
pub async fn raise(s: &AppState, a: NewAlert) -> ApiResult<(Uuid, bool)> {
    let message = cut(&a.message, 255);
    if message.is_empty() {
        return Err(ApiError::BadRequest("message is required".into()));
    }
    let alias = a
        .alias
        .as_deref()
        .map(|x| cut(x, 512))
        .filter(|x| !x.is_empty())
        .unwrap_or_else(|| Uuid::new_v4().to_string());
    let priority = a.priority.clone().unwrap_or_else(|| "P3".into());
    if !valid_priority(&priority) {
        return Err(ApiError::BadRequest("priority must be P1 to P5".into()));
    }
    let tags: Vec<String> = a
        .tags
        .iter()
        .map(|t| cut(t, 50))
        .filter(|t| !t.is_empty())
        .take(20)
        .collect();
    if serde_json::to_string(&a.details).map_or(0, |d| d.len()) > 16 * 1024 {
        return Err(ApiError::BadRequest("details are too large".into()));
    }
    for attempt in 0..3 {
        let mut tx = s.db.begin().await?;
        let open: Option<(Uuid,)> = sqlx::query_as(
            "SELECT id FROM ops_alerts WHERE workspace_id = $1 AND alias = $2 AND status = 'open' FOR UPDATE",
        )
        .bind(a.workspace_id)
        .bind(&alias)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some((id,)) = open {
            sqlx::query("UPDATE ops_alerts SET occurrences = occurrences + 1, last_occurred_at = now(), updated_at = now() WHERE id = $1")
                .bind(id)
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            log(s, id, "repeated", &message, a.actor).await?;
            return Ok((id, false));
        }
        let (number,): (i32,) = sqlx::query_as(
            "UPDATE workspaces SET next_alert_number = next_alert_number + 1 WHERE id = $1 RETURNING next_alert_number - 1",
        )
        .bind(a.workspace_id)
        .fetch_one(&mut *tx)
        .await?;
        let id = Uuid::new_v4();
        let inserted = sqlx::query(
            "INSERT INTO ops_alerts (id, workspace_id, number, message, description, alias, priority, source, entity, tags, details,
                                     integration_id, team_id, escalation_id, created_by)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15)",
        )
        .bind(id)
        .bind(a.workspace_id)
        .bind(number)
        .bind(&message)
        .bind(cut(&a.description, 15000))
        .bind(&alias)
        .bind(&priority)
        .bind(cut(&a.source, 100))
        .bind(cut(&a.entity, 512))
        .bind(&tags)
        .bind(SqlJson(Value::Object(a.details.clone())))
        .bind(a.integration_id)
        .bind(a.team_id)
        .bind(a.escalation_id)
        .bind(a.actor)
        .execute(&mut *tx)
        .await;
        match inserted {
            // Raised at the same moment by another request: count up that one instead.
            Err(sqlx::Error::Database(e)) if e.is_unique_violation() && attempt < 2 => continue,
            r => {
                r?;
            }
        }
        tx.commit().await?;
        log(s, id, "created", "", a.actor).await?;
        if let Some(note) = a.note.as_deref().filter(|n| !n.trim().is_empty()) {
            log(s, id, "note", note, a.actor).await?;
        }
        start_escalation(s, id).await?;
        return Ok((id, true));
    }
    Err(ApiError::Conflict)
}

/// (Re)starts the alert's escalation from its first step; without a policy, the alert's team is
/// told at once.
pub async fn start_escalation(s: &AppState, alert: Uuid) -> ApiResult<()> {
    let row: Option<(Option<Uuid>, Option<Uuid>, Uuid)> = sqlx::query_as(
        "SELECT escalation_id, team_id, workspace_id FROM ops_alerts WHERE id = $1 AND status = 'open'",
    )
    .bind(alert)
    .fetch_optional(&s.db)
    .await?;
    let Some((escalation, team, workspace_id)) = row else {
        return Ok(());
    };
    match escalation {
        Some(e) => {
            let first: Option<(i32,)> = sqlx::query_as(
                "SELECT delay_minutes FROM ops_escalation_steps WHERE escalation_id = $1 ORDER BY sort_order LIMIT 1",
            )
            .bind(e)
            .fetch_optional(&s.db)
            .await?;
            if let Some((delay,)) = first {
                sqlx::query(
                    "UPDATE ops_alerts SET escalation_step = 0, escalation_round = 0, escalation_started = now(),
                            next_escalation_at = now() + make_interval(mins => $2) WHERE id = $1",
                )
                .bind(alert)
                .bind(delay)
                .execute(&s.db)
                .await?;
                if delay == 0 {
                    escalate(s, alert).await?;
                }
            }
        }
        None => {
            if let Some(team) = team {
                let people = resolve_target(s, workspace_id, "team", team).await?;
                notify_alert(s, alert, &people, "team").await?;
            }
        }
    }
    Ok(())
}

async fn notify_alert(s: &AppState, alert: Uuid, people: &[Uuid], why: &str) -> ApiResult<()> {
    if people.is_empty() {
        log(
            s,
            alert,
            "notified",
            &format!("nobody to notify ({why})"),
            None,
        )
        .await?;
        return Ok(());
    }
    let (workspace_id, number, message, priority): (Uuid, i32, String, String) = sqlx::query_as(
        "SELECT workspace_id, number, message, priority FROM ops_alerts WHERE id = $1",
    )
    .bind(alert)
    .fetch_one(&s.db)
    .await?;
    let url = alert_url(s, workspace_id, number).await?;
    let text = format!("[{priority}] Alert #{number}: {message}");
    let mut names = vec![];
    for u in people {
        page(
            s,
            *u,
            workspace_id,
            "ops_alert",
            ("ops_alert", alert),
            &text,
            &url,
        )
        .await;
        let n: Option<(String,)> =
            sqlx::query_as("SELECT first_name || ' ' || last_name FROM users WHERE id = $1")
                .bind(u)
                .fetch_optional(&s.db)
                .await?;
        names.push(n.map(|n| n.0).unwrap_or_default());
    }
    log(
        s,
        alert,
        "notified",
        &format!("{} ({why})", names.join(", ")),
        None,
    )
    .await?;
    Ok(())
}

/// Runs the alert's due escalation step and plans the next one.
async fn escalate(s: &AppState, alert: Uuid) -> ApiResult<()> {
    type Row = (Uuid, Option<Uuid>, i32, i32, Option<DateTime<Utc>>, bool);
    let row: Option<Row> = sqlx::query_as(
        "SELECT workspace_id, escalation_id, escalation_step, escalation_round, escalation_started,
                acknowledged_at IS NULL AND (snoozed_until IS NULL OR snoozed_until <= now())
           FROM ops_alerts WHERE id = $1 AND status = 'open'",
    )
    .bind(alert)
    .fetch_optional(&s.db)
    .await?;
    let Some((workspace_id, Some(escalation), step, round, started, waiting)) = row else {
        return Ok(());
    };
    if !waiting {
        sqlx::query("UPDATE ops_alerts SET next_escalation_at = NULL WHERE id = $1")
            .bind(alert)
            .execute(&s.db)
            .await?;
        return Ok(());
    }
    let steps: Vec<(i32, String, Uuid)> = sqlx::query_as(
        "SELECT delay_minutes, target_type, target_id FROM ops_escalation_steps WHERE escalation_id = $1 ORDER BY sort_order",
    )
    .bind(escalation)
    .fetch_all(&s.db)
    .await?;
    let policy: Option<(Option<i32>, i32)> = sqlx::query_as(
        "SELECT repeat_after_minutes, repeat_count FROM ops_escalations WHERE id = $1",
    )
    .bind(escalation)
    .fetch_optional(&s.db)
    .await?;
    let Some(&(_, ref kind, target)) = steps.get(step as usize) else {
        sqlx::query("UPDATE ops_alerts SET next_escalation_at = NULL WHERE id = $1")
            .bind(alert)
            .execute(&s.db)
            .await?;
        return Ok(());
    };
    let people = resolve_target(s, workspace_id, kind, target).await?;
    log(
        s,
        alert,
        "escalated",
        &format!(
            "step {} of {}{}",
            step + 1,
            steps.len(),
            if round > 0 {
                format!(", round {}", round + 1)
            } else {
                String::new()
            }
        ),
        None,
    )
    .await?;
    notify_alert(s, alert, &people, kind).await?;

    let started = started.unwrap_or_else(Utc::now);
    let next = step as usize + 1;
    let (repeat_after, repeat_count) = policy.unwrap_or((None, 0));
    let plan: Option<(i32, i32, DateTime<Utc>, DateTime<Utc>)> =
        if let Some(&(delay, _, _)) = steps.get(next) {
            Some((
                next as i32,
                round,
                started,
                started + Duration::minutes(i64::from(delay)),
            ))
        } else if let (Some(after), true) = (repeat_after, round < repeat_count) {
            let new_start = Utc::now() + Duration::minutes(i64::from(after));
            let first = steps.first().map_or(0, |s| s.0);
            Some((
                0,
                round + 1,
                new_start,
                new_start + Duration::minutes(i64::from(first)),
            ))
        } else {
            None
        };
    match plan {
        Some((step, round, started, at)) => {
            sqlx::query(
                "UPDATE ops_alerts SET escalation_step = $2, escalation_round = $3, escalation_started = $4, next_escalation_at = $5 WHERE id = $1",
            )
            .bind(alert)
            .bind(step)
            .bind(round)
            .bind(started)
            .bind(at)
            .execute(&s.db)
            .await?;
        }
        None => {
            sqlx::query("UPDATE ops_alerts SET next_escalation_at = NULL WHERE id = $1")
                .bind(alert)
                .execute(&s.db)
                .await?;
        }
    }
    Ok(())
}

pub async fn acknowledge(
    s: &AppState,
    alert: Uuid,
    actor: Option<Uuid>,
    note: &str,
) -> ApiResult<()> {
    let done = sqlx::query(
        "UPDATE ops_alerts SET acknowledged_at = now(), acknowledged_by = $2, next_escalation_at = NULL
          WHERE id = $1 AND status = 'open' AND acknowledged_at IS NULL",
    )
    .bind(alert)
    .bind(actor)
    .execute(&s.db)
    .await?
    .rows_affected();
    if done > 0 {
        log(s, alert, "acknowledged", note, actor).await?;
    }
    Ok(())
}

/// Nobody is on it after all: the escalation starts over.
pub async fn unacknowledge(s: &AppState, alert: Uuid, actor: Option<Uuid>) -> ApiResult<()> {
    let done = sqlx::query(
        "UPDATE ops_alerts SET acknowledged_at = NULL, acknowledged_by = NULL
          WHERE id = $1 AND status = 'open' AND acknowledged_at IS NOT NULL",
    )
    .bind(alert)
    .bind(actor)
    .execute(&s.db)
    .await?
    .rows_affected();
    if done > 0 {
        log(s, alert, "unacknowledged", "", actor).await?;
        start_escalation(s, alert).await?;
    }
    Ok(())
}

pub async fn close(s: &AppState, alert: Uuid, actor: Option<Uuid>, note: &str) -> ApiResult<()> {
    let done = sqlx::query(
        "UPDATE ops_alerts SET status = 'closed', closed_at = now(), closed_by = $2, next_escalation_at = NULL, snoozed_until = NULL
          WHERE id = $1 AND status = 'open'",
    )
    .bind(alert)
    .bind(actor)
    .execute(&s.db)
    .await?
    .rows_affected();
    if done > 0 {
        log(s, alert, "closed", note, actor).await?;
    }
    Ok(())
}

pub async fn snooze(s: &AppState, alert: Uuid, actor: Uuid, until: DateTime<Utc>) -> ApiResult<()> {
    let done = sqlx::query(
        "UPDATE ops_alerts SET snoozed_until = $2, next_escalation_at = NULL WHERE id = $1 AND status = 'open'",
    )
    .bind(alert)
    .bind(until)
    .execute(&s.db)
    .await?
    .rows_affected();
    if done > 0 {
        log(s, alert, "snoozed", &until.to_rfc3339(), Some(actor)).await?;
    }
    Ok(())
}

/// An integration as alerts need it: id, workspace, team, escalation, default priority.
pub type IntegrationRow = (Uuid, Uuid, Option<Uuid>, Option<Uuid>, String);

/// A mail to an integration's address raises an alert: the subject is its message (and alias, so
/// a monitoring tool mailing the same problem again only counts up), the text its description.
/// Unlike requests, automatic mail is what monitoring sends, so it is taken.
pub async fn alert_from_mail(
    s: &AppState,
    local: &str,
    mail: &crate::services::service_desk::inbound::Mail,
) -> ApiResult<()> {
    let row: Option<IntegrationRow> = sqlx::query_as(
        "UPDATE ops_integrations SET last_used_at = now() WHERE email_local = $1 AND enabled
         RETURNING id, workspace_id, team_id, escalation_id, default_priority",
    )
    .bind(local)
    .fetch_optional(&s.db)
    .await?;
    let Some((id, workspace_id, team_id, escalation_id, priority)) = row else {
        return Ok(());
    };
    let message = if mail.subject.is_empty() {
        format!("Mail from {}", mail.from_email)
    } else {
        mail.subject.clone()
    };
    raise(
        s,
        NewAlert {
            workspace_id,
            alias: Some(format!("mail:{}", message.to_lowercase())),
            message,
            description: mail.body.clone(),
            priority: Some(priority),
            source: "email".into(),
            entity: mail.from_email.clone(),
            tags: vec![],
            details: serde_json::Map::new(),
            integration_id: Some(id),
            team_id,
            escalation_id,
            actor: None,
            note: None,
        },
    )
    .await?;
    Ok(())
}

// ---- background -------------------------------------------------------------------------------

const TICK: StdDuration = StdDuration::from_secs(30);

pub async fn run(state: AppState) {
    tokio::time::sleep(StdDuration::from_secs(7)).await;
    loop {
        if let Err(e) = tick(&state).await {
            tracing::warn!(error = %e, "operations tick failed");
        }
        tokio::time::sleep(TICK).await;
    }
}

/// Runs due escalation steps and wakes snoozed alerts. Public so tests can drive it.
pub async fn tick(s: &AppState) -> ApiResult<()> {
    // Snoozed alerts that are due again: unless someone is on them, they escalate anew.
    let woke: Vec<(Uuid, bool)> = sqlx::query_as(
        "UPDATE ops_alerts SET snoozed_until = NULL
          WHERE id IN (SELECT id FROM ops_alerts WHERE status = 'open' AND snoozed_until <= now()
                        ORDER BY snoozed_until LIMIT 100 FOR UPDATE SKIP LOCKED)
          RETURNING id, acknowledged_at IS NULL",
    )
    .fetch_all(&s.db)
    .await?;
    for (id, unacked) in woke {
        log(s, id, "snoozed", "snooze ended", None).await?;
        if unacked {
            start_escalation(s, id).await?;
        }
    }
    // Claim due steps: moving `next_escalation_at` out of the way first means a second instance
    // does not pick the same step; `escalate` sets the real next time.
    let due: Vec<(Uuid,)> = sqlx::query_as(
        "UPDATE ops_alerts SET next_escalation_at = now() + interval '5 minutes'
          WHERE id IN (SELECT id FROM ops_alerts WHERE status = 'open' AND next_escalation_at <= now()
                        ORDER BY next_escalation_at LIMIT 100 FOR UPDATE SKIP LOCKED)
          RETURNING id",
    )
    .fetch_all(&s.db)
    .await?;
    for (id,) in due {
        if let Err(e) = escalate(s, id).await {
            tracing::warn!(error = %e, alert = %id, "escalation step failed");
        }
    }
    Ok(())
}
