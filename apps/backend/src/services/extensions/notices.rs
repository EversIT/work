//! What work tells the administrators about the apps on its own: mail, written once per event.
//!
//! The texts carry only what an app's package says about itself (escaped) and dates; never a secret, a
//! token or what a service answered.

use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use sqlx::{PgConnection, PgPool};

use super::manifest::Manifest;
use crate::{routes::extension_runtime::expiries, services::mailer, state::AppState};

/// How long before its end a secret is announced: the same as the warning in the apps list.
pub const WARN_DAYS: i64 = 14;

/// The addresses of the active instance administrators.
pub async fn administrators(db: &PgPool) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT email::text FROM users WHERE is_instance_admin AND deleted_at IS NULL AND disabled_at IS NULL ORDER BY email",
    )
    .fetch_all(db)
    .await
    .unwrap_or_default()
}

/// A subject line is one line.
pub fn subject(text: &str) -> String {
    text.replace(['\r', '\n'], " ")
}

pub struct Mail {
    pub subject: String,
    pub html: String,
}

/// Finds the secrets that run out within `WARN_DAYS` (or have) and that nobody was told about yet, writes
/// down that they are being told, and returns one mail per app. The caller sends them **after** its
/// transaction has been committed: a rolled-back write must not leave a mail behind that is sent again.
pub async fn expiry(
    s: &AppState,
    tx: &mut PgConnection,
    now: DateTime<Utc>,
) -> Result<Vec<Mail>, sqlx::Error> {
    if !mailer::enabled(s) {
        return Ok(Vec::new());
    }
    let rows: Vec<(uuid::Uuid, String, Value, Value, Value)> = sqlx::query_as(
        "SELECT i.id, i.ext_id, p.manifest, i.secret_expires, i.secret_expiry_warned
           FROM extension_installations i JOIN extension_packages p ON p.id = i.package_id
          WHERE i.status = 'enabled' AND i.secret_expires <> '{}'::jsonb
          ORDER BY i.ext_id
            FOR UPDATE OF i",
    )
    .fetch_all(&mut *tx)
    .await?;
    let by = now + Duration::days(WARN_DAYS);
    let mut mails = Vec::new();
    let admins = administrators(&s.db).await.len();
    for (id, ext_id, manifest, expires, warned) in rows {
        let times = expiries(&expires);
        let mut new_warned = serde_json::Map::new();
        let mut lines = Vec::new();
        let mut keys = Vec::new();
        for (key, t) in &times {
            let Some(raw) = expires.get(key).and_then(Value::as_str) else {
                continue;
            };
            if *t > by {
                continue;
            }
            new_warned.insert(key.clone(), json!(raw));
            if warned.get(key).and_then(Value::as_str) == Some(raw) {
                continue; // told already
            }
            keys.push(key.clone());
            let label = Manifest::parse(&serde_json::to_vec(&manifest).unwrap_or_default())
                .ok()
                .and_then(|m| {
                    m.settings.and_then(|v| {
                        v.into_iter()
                            .find(|x| &x.key == key)
                            .map(|x| x.label.english().to_owned())
                    })
                })
                .filter(|l| !l.is_empty())
                .unwrap_or_else(|| key.clone());
            let when = t.format("%Y-%m-%d %H:%M UTC");
            lines.push(format!(
                "<li><strong>{}</strong>: {} {}</li>",
                mailer::escape_html(&label),
                if *t <= now {
                    "ran out on"
                } else {
                    "runs out on"
                },
                when
            ));
        }
        if keys.is_empty() {
            continue;
        }
        sqlx::query("UPDATE extension_installations SET secret_expiry_warned = $2 WHERE id = $1")
            .bind(id)
            .bind(Value::Object(new_warned))
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO admin_audit (actor, action, target, detail) VALUES (NULL, 'extension.secret_expiry_warned', $1, $2)")
            .bind(&ext_id)
            .bind(json!({"keys": keys, "mailed": admins}))
            .execute(&mut *tx)
            .await?;
        let name = Manifest::parse(&serde_json::to_vec(&manifest).unwrap_or_default())
            .map(|m| m.name)
            .unwrap_or_else(|_| ext_id.clone());
        let link = mailer::escape_html(&format!("{}/admin/apps", s.config.frontend_url));
        mails.push(Mail {
            subject: subject(&format!("work: a secret of {name} runs out soon")),
            html: format!(
                "<p>The app <strong>{}</strong> uses secrets that stop being valid:</p><ul>{}</ul>\
                 <p>When one has run out, the app can no longer use it. Enter a new value and a new time in the settings of the app before that.</p>\
                 <p><a href=\"{link}\">Open the apps</a></p>\
                 <p>You get this e-mail because you administer this work instance. It is sent once for each time a secret is given.</p>",
                mailer::escape_html(&name),
                lines.concat()
            ),
        });
    }
    Ok(mails)
}

/// Sends what `expiry` made to every administrator.
pub async fn send(s: &AppState, mails: Vec<Mail>) {
    if mails.is_empty() {
        return;
    }
    let admins = administrators(&s.db).await;
    for m in mails {
        for to in &admins {
            mailer::send(s, to.clone(), m.subject.clone(), m.html.clone());
        }
    }
}
