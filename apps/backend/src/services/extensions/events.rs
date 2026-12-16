//! Events for apps that run their own server or a module. When something happens (an issue is created, changed,
//! moved; a comment is written) it is written to an outbox for every app that asked for it and may
//! have it, and a background job delivers it, signed like every call to an app (`runtime.rs`).
//!
//! An app gets an event only if it is enabled, declares the event in `contributes.events`, holds
//! `events:receive`, and either is connected and has an `eventsPath` (a server) or is a module, and holds the scope for the
//! data in it: `read:issue` for the issue events, plus `read:comment` for comments. What leaves work
//! is small: ids, the issue's key and title, and what changed; the app reads more through the bridge
//! or the API if it was granted the scopes.

use std::{collections::BTreeMap, time::Duration};

use serde_json::{json, Value};
use uuid::Uuid;

use super::{
    manifest::{Manifest, RuntimeType},
    module::{self, Start, Target},
    runtime,
    wasm::WasmError,
};
use crate::{
    services::{events::Event, notify::card_title},
    state::AppState,
};

const TICK: Duration = Duration::from_secs(5);
/// How many events are claimed, and so delivered at the same time, per pass.
const BATCH: i64 = 20;
/// Tries per event; the wait before try n+1 is `BACKOFF[n-1]` seconds.
const BACKOFF: [i64; 5] = [30, 120, 600, 3600, 21600];
/// Waiting events per app. More are dropped: a server that is away must not fill the database.
const MAX_PENDING: i64 = 1000;
/// Failed attempts in a row after which an app is switched off.
const MAX_FAILURES: i32 = 30;
/// How long an event waits when the instance had no free place to run a module.
const BUSY_WAIT: f64 = 15.0;
/// A claimed event that is not settled within this time (the server stopped) is tried again.
const LEASE_SECONDS: i32 = 120;

/// What `event` is called to apps, and the scopes an app needs to get it.
fn name_of(event: &Event) -> Option<(&'static str, &'static [&'static str])> {
    match event {
        Event::CardCreated { .. } => Some(("issue.created", &["read:issue"])),
        Event::FieldUpdated { .. } => Some(("issue.updated", &["read:issue"])),
        Event::StageUpdated { .. } => Some(("issue.stage_changed", &["read:issue"])),
        Event::CommentCreated { .. } => Some(("comment.created", &["read:issue", "read:comment"])),
        Event::CardChanged { .. } => None,
    }
}

/// Writes `event` to the outbox of every app that gets it.
pub async fn handle_event(s: &AppState, event: &Event) -> Result<(), sqlx::Error> {
    let Some((name, needs)) = name_of(event) else {
        return Ok(());
    };
    let apps: Vec<(Uuid,)> = sqlx::query_as(
        "SELECT i.id FROM extension_installations i JOIN extension_packages p ON p.id = i.package_id
          WHERE i.status = 'enabled'
            AND ((i.connected_at IS NOT NULL
                  AND p.manifest #>> '{runtime,type}' = 'http'
                  AND p.manifest #>> '{runtime,http,eventsPath}' IS NOT NULL)
                 OR p.manifest #>> '{runtime,type}' = 'wasm')
            AND p.manifest #> '{contributes,events}' ? $1
            AND i.granted_scopes ? 'events:receive'
            AND i.granted_scopes @> $2::jsonb",
    )
    .bind(name)
    .bind(json!(needs))
    .fetch_all(&s.db)
    .await?;
    if apps.is_empty() {
        return Ok(());
    }
    let payload = payload_of(s, name, event).await?;
    for (id,) in apps {
        // The check and the insert in one statement, so a flood cannot overshoot the limit.
        sqlx::query(
            "INSERT INTO extension_events (installation_id, event, payload)
             SELECT $1, $2, $3 WHERE (SELECT count(*) FROM extension_events WHERE installation_id = $1) < $4",
        )
        .bind(id)
        .bind(name)
        .bind(&payload)
        .bind(MAX_PENDING)
        .execute(&s.db)
        .await?;
    }
    Ok(())
}

async fn payload_of(s: &AppState, name: &str, event: &Event) -> Result<Value, sqlx::Error> {
    let (card_id, workspace_id, actor, change) = match event {
        Event::CardCreated {
            card_id,
            workspace_id,
            ..
        } => (*card_id, *workspace_id, None, json!({})),
        Event::FieldUpdated {
            card_id,
            workspace_id,
            slug,
            old,
            new,
            actor,
            ..
        } => (
            *card_id,
            *workspace_id,
            *actor,
            json!({"field": slug, "old": old, "new": new}),
        ),
        Event::StageUpdated {
            card_id,
            workspace_id,
            from,
            to,
            actor,
            ..
        } => {
            let name_of = |id: Option<Uuid>| async move {
                match id {
                    Some(id) => {
                        sqlx::query_scalar::<_, String>(
                            "SELECT name FROM list_stages WHERE id = $1",
                        )
                        .bind(id)
                        .fetch_optional(&s.db)
                        .await
                    }
                    None => Ok(None),
                }
            };
            let (a, b) = (name_of(*from).await?, name_of(Some(*to)).await?);
            (*card_id, *workspace_id, *actor, json!({"from": a, "to": b}))
        }
        Event::CommentCreated {
            card_id,
            workspace_id,
            activity_id,
            actor,
            ..
        } => (
            *card_id,
            *workspace_id,
            *actor,
            json!({"commentId": activity_id}),
        ),
        Event::CardChanged { .. } => return Ok(Value::Null),
    };
    let key: Option<(Option<String>, i32)> = sqlx::query_as(
        "SELECT w.key_prefix, c.number FROM cards c JOIN workspaces w ON w.id = c.workspace_id WHERE c.id = $1",
    )
    .bind(card_id)
    .fetch_optional(&s.db)
    .await?;
    let key = key.map(|(p, n)| format!("{}-{n}", p.unwrap_or_default()));
    let title = card_title(s, card_id).await?;
    Ok(json!({
        "event": name,
        "occurredAt": chrono::Utc::now(),
        "workspace": {"id": workspace_id},
        "issue": {"id": card_id, "key": key, "title": title},
        "actor": actor.map(|a| json!({"id": a})),
        "change": change,
    }))
}

// ---- delivery ---------------------------------------------------------------------------------------

#[derive(sqlx::FromRow)]
struct Due {
    id: i64,
    installation_id: Uuid,
    event: String,
    payload: Value,
    attempts: i32,
    ext_id: String,
    manifest: Value,
    secret_enc: Option<Vec<u8>>,
    settings: Value,
    settings_enc: Option<Vec<u8>>,
    allow_private: bool,
    sha256: String,
    storage_key: String,
    granted_scopes: Value,
    granted_egress: Value,
}

pub async fn run(s: AppState) {
    tokio::time::sleep(Duration::from_secs(20)).await;
    loop {
        match deliver_due(&s).await {
            Ok(n) if n == BATCH as usize => continue, // more may be waiting
            Ok(_) => {}
            Err(e) => tracing::warn!(error = %e, "delivering events to apps failed"),
        }
        tokio::time::sleep(TICK).await;
    }
}

/// One pass: claims the events that are due and delivers them. Returns how many it claimed.
pub async fn deliver_due(s: &AppState) -> Result<usize, sqlx::Error> {
    // Claiming pushes `next_at` out, so a pass that dies midway leaves the events to be retried later.
    let due: Vec<Due> = sqlx::query_as(
        "WITH claimed AS (
             UPDATE extension_events SET next_at = now() + make_interval(secs => $2)
              WHERE id IN (SELECT id FROM extension_events WHERE next_at <= now()
                            ORDER BY next_at, id LIMIT $1 FOR UPDATE SKIP LOCKED)
          RETURNING id, installation_id, event, payload, attempts)
         SELECT c.id, c.installation_id, c.event, c.payload, c.attempts, i.ext_id, p.manifest,
                i.secret_enc, i.settings, i.settings_enc, i.allow_private,
                p.sha256, p.storage_key, i.granted_scopes, i.granted_egress
           FROM claimed c
           JOIN extension_installations i ON i.id = c.installation_id
           JOIN extension_packages p ON p.id = i.package_id
          WHERE i.status = 'enabled'
            AND (i.connected_at IS NOT NULL OR p.manifest #>> '{runtime,type}' = 'wasm')",
    )
    .bind(BATCH)
    .bind(LEASE_SECONDS)
    .fetch_all(&s.db)
    .await?;
    let n = due.len();
    let tasks: Vec<_> = due
        .into_iter()
        .map(|d| {
            let s = s.clone();
            tokio::spawn(async move { deliver(&s, d).await })
        })
        .collect();
    for t in tasks {
        let _ = t.await;
    }
    // What belongs to an app that is off or not connected waits for it; very old events go.
    sqlx::query("DELETE FROM extension_events WHERE created_at < now() - interval '3 days'")
        .execute(&s.db)
        .await?;
    Ok(n)
}

async fn deliver(s: &AppState, d: Due) {
    let outcome = send(s, &d).await;
    if let Err(e) = settle(s, &d, outcome).await {
        tracing::warn!(error = %e, app = %d.ext_id, "recording an event delivery failed");
    }
}

/// Why an event was not taken.
enum Fail {
    /// Another try can help; counts against the app.
    Retry(String),
    /// Another try changes nothing; the event is dropped; counts against the app.
    Drop(String),
    /// Nobody was free to take it (the instance is busy): not the app's fault, so nothing is counted
    /// and the event is tried again soon.
    Busy,
}

/// What an app's answer to an event means: 2xx taken, 4xx not worth another try (408 and 429 may pass).
fn judge(status: u16) -> Result<(), Fail> {
    match status {
        200..=299 => Ok(()),
        400..=499 if status != 408 && status != 429 => {
            Err(Fail::Drop(format!("the app answered {status}")))
        }
        n => Err(Fail::Retry(format!("the app answered {n}"))),
    }
}

async fn send(s: &AppState, d: &Due) -> Result<(), Fail> {
    let manifest =
        Manifest::parse(&serde_json::to_vec(&d.manifest).map_err(|e| Fail::Drop(e.to_string()))?)
            .map_err(|e| Fail::Drop(e.to_string()))?;
    if manifest.runtime.kind == RuntimeType::Wasm {
        return send_to_module(s, d, &manifest).await;
    }
    let path = manifest
        .runtime
        .http
        .as_ref()
        .and_then(|h| h.events_path.clone())
        .ok_or(Fail::Drop("the app has no events path".to_owned()))?;
    let key = s
        .config
        .encryption_key
        .as_ref()
        .ok_or(Fail::Drop("no encryption key".to_owned()))?;
    let mut values: BTreeMap<String, Value> =
        serde_json::from_value(d.settings.clone()).unwrap_or_default();
    if let Some(sealed) = &d.settings_enc {
        values.extend(runtime::open_settings(key, d.installation_id, sealed));
    }
    let secret = d
        .secret_enc
        .as_deref()
        .and_then(|b| runtime::open_secret(key, d.installation_id, b))
        .ok_or(Fail::Drop("no secret".to_owned()))?;
    let url =
        runtime::target(&manifest, &values, &path, false).map_err(|e| Fail::Drop(e.to_string()))?;
    let body = serde_json::to_vec(&d.payload).map_err(|e| Fail::Drop(e.to_string()))?;
    let answer = runtime::post_event(
        s,
        d.installation_id,
        &secret,
        &url,
        &d.event,
        body,
        d.allow_private,
    )
    .await
    .map_err(|e| Fail::Retry(e.to_string()))?;
    judge(answer.status)
}

/// A module is called with `{"event": "<name>", "payload": {…}}` and answers `{"status": 2xx}` if it took
/// it. Nobody is behind the call, so it has no API; it may use `setting` and `fetch`.
async fn send_to_module(s: &AppState, d: &Due, manifest: &Manifest) -> Result<(), Fail> {
    let t = Target {
        installation: d.installation_id,
        ext_id: &d.ext_id,
        manifest,
        sha256: &d.sha256,
        storage_key: &d.storage_key,
        granted_scopes: &d.granted_scopes,
        granted_egress: &d.granted_egress,
        settings: &d.settings,
        settings_enc: d.settings_enc.as_deref(),
    };
    let request = json!({"event": d.event, "payload": d.payload});
    match module::run(s, &t, &request, Start::Event).await {
        Ok(answer) => judge(answer["status"].as_u64().unwrap_or(0) as u16),
        Err(WasmError::Busy) => Err(Fail::Busy),
        Err(e @ (WasmError::Invalid(_) | WasmError::TooLarge)) => Err(Fail::Drop(e.to_string())),
        Err(e) => Err(Fail::Retry(e.to_string())),
    }
}

async fn settle(s: &AppState, d: &Due, outcome: Result<(), Fail>) -> Result<(), sqlx::Error> {
    match outcome {
        Ok(()) => {
            sqlx::query("DELETE FROM extension_events WHERE id = $1")
                .bind(d.id)
                .execute(&s.db)
                .await?;
            sqlx::query("UPDATE extension_installations SET event_failures = 0 WHERE id = $1 AND event_failures <> 0")
                .bind(d.installation_id)
                .execute(&s.db)
                .await?;
        }
        Err(Fail::Busy) => {
            sqlx::query("UPDATE extension_events SET next_at = now() + make_interval(secs => $2) WHERE id = $1")
                .bind(d.id)
                .bind(BUSY_WAIT)
                .execute(&s.db)
                .await?;
        }
        Err(Fail::Retry(why)) => failed(s, d, true, why).await?,
        Err(Fail::Drop(why)) => failed(s, d, false, why).await?,
    }
    Ok(())
}

/// The app did not take the event: another try later if `retry` and tries are left, else the event
/// goes. Either way it counts against the app, and an app that fails too often is switched off.
async fn failed(s: &AppState, d: &Due, retry: bool, why: String) -> Result<(), sqlx::Error> {
    let attempts = d.attempts + 1;
    match BACKOFF.get(d.attempts as usize).filter(|_| retry) {
        Some(wait) => {
            sqlx::query("UPDATE extension_events SET attempts = $2, last_error = $3, next_at = now() + make_interval(secs => $4) WHERE id = $1")
                    .bind(d.id)
                    .bind(attempts)
                    .bind(why.chars().take(300).collect::<String>())
                    .bind(*wait as f64)
                    .execute(&s.db)
                    .await?;
        }
        // Out of tries, or not worth another: the event is dropped.
        None => {
            sqlx::query("DELETE FROM extension_events WHERE id = $1")
                .bind(d.id)
                .execute(&s.db)
                .await?;
        }
    }
    let failures: i32 = sqlx::query_scalar(
            "UPDATE extension_installations SET event_failures = event_failures + 1 WHERE id = $1 RETURNING event_failures",
        )
        .bind(d.installation_id)
        .fetch_one(&s.db)
        .await?;
    if failures >= MAX_FAILURES {
        stop(s, d, &why).await?;
    }
    Ok(())
}

/// An app that has not taken an event for a long time (its server, or its module): it is switched off,
/// and the administrators can see why in the audit log.
async fn stop(s: &AppState, d: &Due, why: &str) -> Result<(), sqlx::Error> {
    let done = sqlx::query(
        "UPDATE extension_installations SET status = 'disabled', event_failures = 0, updated_at = now()
          WHERE id = $1 AND status = 'enabled'",
    )
    .bind(d.installation_id)
    .execute(&s.db)
    .await?;
    if done.rows_affected() > 0 {
        tracing::warn!(app = %d.ext_id, "app switched off: it does not take events");
        sqlx::query("INSERT INTO admin_audit (actor, action, target, detail) VALUES (NULL, 'extension.events_stopped', $1, $2)")
            .bind(&d.ext_id)
            .bind(json!({"lastError": why.chars().take(300).collect::<String>()}))
            .execute(&s.db)
            .await?;
    }
    Ok(())
}
