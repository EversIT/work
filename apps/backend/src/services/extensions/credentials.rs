//! Tokens that work gets for an app from a service and keeps fresh (OAuth), so that a module can use a token
//! that runs out without ever holding one.
//!
//! * A module writes the credential's key where it would write a secret's (`secret.<key>`, in a header of
//!   `fetch`). `token` gives the current access token and renews it first if it is about to run out.
//! * Three ways to get one: `client_credentials` (work asks with the client's id and secret), `refresh_token`
//!   (the administrator enters a refresh token) and `authorization_code` (the administrator signs in at the
//!   service in the browser; `routes::extension_credentials`).
//! * A renewal happens under a lock on the credential's row, so that two calls, or two instances of work,
//!   never renew at once: a service that rotates refresh tokens would refuse the second and end the
//!   connection. What was renewed meanwhile is used instead.
//! * The request goes through the same checks as everything an app sends (`outbound`): https, no internal
//!   address, no redirect, bounded, and only to an origin the administrator approved for this app.
//! * Tokens are sealed per installation. What the service answers is never stored or logged except its error
//!   code. A service that refuses the grant (`invalid_grant` and the like) ends the use of the credential
//!   until the administrator connects again or changes its settings; an outage does not.

use std::time::Duration;

use base64::{engine::general_purpose::STANDARD as B64, Engine};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use uuid::Uuid;

use super::{
    egress::origin_allowed,
    manifest::{Credential, Manifest},
    outbound::{self, Outgoing, SendError},
    runtime,
};
use crate::{services::mailer, state::AppState};

pub const NOT_CONNECTED: &str = "this credential is not connected";
pub const NEEDS_CONNECT: &str = "this credential has to be connected again";
pub const UNAVAILABLE: &str = "no token could be obtained";

/// A token is renewed this long before it runs out, so a call never starts with one about to.
const MARGIN_SECS: i64 = 60;
const LONGEST_WAIT: Duration = Duration::from_secs(15);
const MAX_ANSWER: usize = 64 * 1024;
const LONGEST_TOKEN: usize = 4096;

/// What the service answered to a token request.
struct Issued {
    access: String,
    refresh: Option<String>,
    expires_in: i64,
}

enum Refused {
    /// The service refused the grant: it will not change by asking again.
    Grant(String),
    /// Nothing usable came back (an outage, an answer that is not a token): try again later.
    Unavailable,
}

/// Everything a renewal needs about an installation.
pub struct Context {
    pub ext_id: String,
    pub app_name: String,
    pub cred: Credential,
    values: std::collections::BTreeMap<String, Value>,
    egress: Vec<String>,
}

impl Context {
    pub fn text(&self, key: &str) -> Option<&str> {
        self.values
            .get(key)
            .and_then(Value::as_str)
            .filter(|v| !v.is_empty())
    }
}

pub async fn context(s: &AppState, installation: Uuid, key: &str) -> Option<Context> {
    let (manifest, settings, enc, granted): (Value, Value, Option<Vec<u8>>, Value) = sqlx::query_as(
        "SELECT p.manifest, i.settings, i.settings_enc, i.granted_egress
           FROM extension_installations i JOIN extension_packages p ON p.id = i.package_id WHERE i.id = $1",
    )
    .bind(installation)
    .fetch_optional(&s.db)
    .await
    .ok()??;
    let manifest: Manifest = serde_json::from_value(manifest).ok()?;
    let cred = manifest
        .credentials
        .iter()
        .flatten()
        .find(|c| c.key == key)?
        .clone();
    let mut values: std::collections::BTreeMap<String, Value> =
        serde_json::from_value(settings).unwrap_or_default();
    if let Some(sealed) = enc {
        values.extend(runtime::open_settings(
            s.config.encryption_key.as_ref()?,
            installation,
            &sealed,
        ));
    }
    Some(Context {
        app_name: manifest.name,
        ext_id: manifest.id,
        cred,
        values,
        egress: serde_json::from_value(granted).unwrap_or_default(),
    })
}

pub fn redirect_uri(s: &AppState) -> String {
    format!(
        "{}/api/v1/auth/extensions/oauth/callback",
        s.config.frontend_url
    )
}

/// An access token is a header value: visible ASCII, no spaces, and not unreasonably long.
fn fit_token(t: &str) -> bool {
    !t.is_empty() && t.len() <= LONGEST_TOKEN && t.bytes().all(|b| (0x21..0x7f).contains(&b))
}

/// An error code of the service, kept only if it is a plain word (that is all that is ever stored).
fn code_of(v: &Value) -> String {
    v["error"]
        .as_str()
        .filter(|c| {
            !c.is_empty() && c.len() <= 40 && c.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
        })
        .unwrap_or("rejected")
        .to_owned()
}

/// Asks the token address. `params` are the grant's own fields; the client signs in as the credential says.
async fn ask(s: &AppState, ctx: &Context, params: Vec<(&str, String)>) -> Result<Issued, Refused> {
    #[allow(unused_mut)]
    let mut url = url::Url::parse(&ctx.cred.token_url).map_err(|_| Refused::Unavailable)?;
    // A manifest takes only https addresses, and a test server speaks http: tests reach it over http.
    #[cfg(test)]
    if s.config.extensions_allow_http && url.host_str() == Some("127.0.0.1") {
        let _ = url.set_scheme("http");
    }
    // Only an origin the administrator approved for this app, whatever the manifest says.
    if !origin_allowed(&url, &ctx.egress, s.config.extensions_allow_http) {
        tracing::warn!(app = %ctx.ext_id, "a token address is not on the approved list");
        return Err(Refused::Unavailable);
    }
    let client_id = ctx
        .text(&ctx.cred.client_id)
        .ok_or(Refused::Unavailable)?
        .to_owned();
    let client_secret = ctx
        .cred
        .client_secret
        .as_deref()
        .and_then(|k| ctx.text(k))
        .map(str::to_owned);
    if ctx.cred.client_secret.is_some() && client_secret.is_none() {
        return Err(Refused::Unavailable);
    }
    // The body is built in one go: the encoder is not something to hold across a wait.
    let (body, headers) = {
        let mut form = url::form_urlencoded::Serializer::new(String::new());
        for (k, v) in &params {
            form.append_pair(k, v);
        }
        let scopes = ctx.cred.scopes.as_deref().unwrap_or_default();
        if !scopes.is_empty() {
            form.append_pair("scope", &scopes.join(" "));
        }
        let mut headers = vec![
            (
                "content-type".to_owned(),
                "application/x-www-form-urlencoded".to_owned(),
            ),
            ("accept".to_owned(), "application/json".to_owned()),
        ];
        if ctx.cred.client_auth.as_deref() == Some("basic") {
            let enc =
                |v: &str| url::form_urlencoded::byte_serialize(v.as_bytes()).collect::<String>();
            let pair = format!(
                "{}:{}",
                enc(&client_id),
                enc(client_secret.as_deref().unwrap_or(""))
            );
            headers.push((
                "authorization".to_owned(),
                format!("Basic {}", B64.encode(pair)),
            ));
        } else {
            form.append_pair("client_id", &client_id);
            if let Some(sec) = &client_secret {
                form.append_pair("client_secret", sec);
            }
        }
        (form.finish().into_bytes(), headers)
    };
    let sent = outbound::send(Outgoing {
        method: reqwest::Method::POST,
        url: url.as_str(),
        headers,
        body,
        allow_http: s.config.extensions_allow_http,
        allow_private: s.config.extensions_allow_private,
        timeout: LONGEST_WAIT,
        max_answer: MAX_ANSWER,
        user_agent: "work-app/1",
        keep_headers: &[],
    })
    .await;
    let reply = match sent {
        Ok(r) => r,
        Err(SendError::Failed(_) | SendError::TimedOut | SendError::Refused(_)) => {
            return Err(Refused::Unavailable)
        }
    };
    let body: Value = serde_json::from_slice(&reply.body).unwrap_or(Value::Null);
    if reply.status == 200 {
        let access = body["access_token"].as_str().filter(|t| fit_token(t));
        return match access {
            Some(a) => Ok(Issued {
                access: a.to_owned(),
                refresh: body["refresh_token"]
                    .as_str()
                    .filter(|t| fit_token(t))
                    .map(str::to_owned),
                expires_in: body["expires_in"]
                    .as_i64()
                    .unwrap_or(3600)
                    .clamp(MARGIN_SECS * 2, 86_400),
            }),
            None => Err(Refused::Unavailable),
        };
    }
    // 400 and 401 with a grant error are the service saying no; anything else is trouble on its side.
    if matches!(reply.status, 400 | 401)
        && matches!(
            body["error"].as_str(),
            Some(
                "invalid_grant"
                    | "invalid_client"
                    | "unauthorized_client"
                    | "invalid_scope"
                    | "unsupported_grant_type"
                    | "invalid_request"
            )
        )
    {
        return Err(Refused::Grant(code_of(&body)));
    }
    Err(Refused::Unavailable)
}

/// Tells the administrators that a credential has to be connected again: the app cannot reach the service
/// until one of them does it. One mail per administrator, only when it happens (not on every call that is
/// refused afterwards), and nothing but who, what and where to go: no token, nothing the service said.
async fn tell_administrators(s: &AppState, ctx: &Context, code: &str) -> usize {
    if !mailer::enabled(s) {
        return 0;
    }
    let admins: Vec<(String,)> = sqlx::query_as(
        "SELECT email FROM users WHERE is_instance_admin AND deleted_at IS NULL AND disabled_at IS NULL ORDER BY email",
    )
    .fetch_all(&s.db)
    .await
    .unwrap_or_default();
    let (app, credential) = (
        mailer::escape_html(&ctx.app_name),
        mailer::escape_html(ctx.cred.label.english()),
    );
    let link = mailer::escape_html(&format!("{}/admin/apps", s.config.frontend_url));
    let html = format!(
        "<p>The app <strong>{app}</strong> has lost its connection to <strong>{credential}</strong>.</p>\
         <p>The service refused the access it had ({}). Until someone connects it again, the app cannot use the service.</p>\
         <p><a href=\"{link}\">Open the apps</a>, open the settings of {app} and sign in again or check the connection.</p>\
         <p>You get this e-mail because you administer this work instance. It is sent once when the connection is lost.</p>",
        mailer::escape_html(code),
    );
    let subject = format!(
        "work: {} has to be connected again",
        ctx.app_name.replace(['\r', '\n'], " ")
    );
    let n = admins.len();
    for (to,) in admins {
        mailer::send(s, to, subject.clone(), html.clone());
    }
    n
}

async fn audit(s: &AppState, actor: Option<Uuid>, ctx: &Context, event: &str, detail: Value) {
    let host = url::Url::parse(&ctx.cred.token_url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned));
    let mut d = json!({"credential": ctx.cred.key, "event": event, "host": host});
    if let (Some(o), Some(x)) = (d.as_object_mut(), detail.as_object()) {
        o.extend(x.clone());
    }
    let _ = sqlx::query(
        "INSERT INTO admin_audit (actor, action, target, detail) VALUES ($1, 'extension.credential', $2, $3)",
    )
    .bind(actor)
    .bind(&ctx.ext_id)
    .bind(d)
    .execute(&s.db)
    .await;
}

type Stored = (
    Option<Vec<u8>>,
    Option<Vec<u8>>,
    Option<DateTime<Utc>>,
    String,
);

async fn stored(s: &AppState, installation: Uuid, key: &str) -> Option<Stored> {
    sqlx::query_as(
        "SELECT access_enc, refresh_enc, expires_at, status FROM extension_credentials WHERE installation_id = $1 AND key = $2",
    )
    .bind(installation)
    .bind(key)
    .fetch_optional(&s.db)
    .await
    .ok()?
}

fn usable(row: &Stored, enc: &[u8; 32], installation: Uuid, key: &str) -> Option<String> {
    let (Some(a), _, Some(exp), _) = row else {
        return None;
    };
    if *exp - chrono::Duration::seconds(MARGIN_SECS) <= Utc::now() {
        return None;
    }
    runtime::open_token(enc, installation, key, "access", a)
}

/// The access token of a credential, renewed first if it is about to run out. The error is what a module
/// is told: it never carries a token or what the service said.
pub async fn token(s: &AppState, installation: Uuid, key: &str) -> Result<String, &'static str> {
    let enc = s.config.encryption_key.as_ref().ok_or(UNAVAILABLE)?;
    if let Some(row) = stored(s, installation, key).await {
        if row.3 == "needs_connect" {
            return Err(NEEDS_CONNECT);
        }
        if let Some(t) = usable(&row, enc, installation, key) {
            return Ok(t);
        }
    }
    renew(s, installation, key, None, false).await
}

/// Renews now: asks the service for a token whatever the current one is worth. For the grants that need
/// no person (`client_credentials`, `refresh_token`); this is what "check the connection" does.
pub async fn check(
    s: &AppState,
    installation: Uuid,
    key: &str,
    actor: Uuid,
) -> Result<(), &'static str> {
    renew(s, installation, key, Some(actor), true)
        .await
        .map(|_| ())
}

async fn renew(
    s: &AppState,
    installation: Uuid,
    key: &str,
    actor: Option<Uuid>,
    force: bool,
) -> Result<String, &'static str> {
    let enc = s.config.encryption_key.as_ref().ok_or(UNAVAILABLE)?;
    let ctx = context(s, installation, key)
        .await
        .ok_or("no such secret")?;
    let mut tx = s.db.begin().await.map_err(|_| UNAVAILABLE)?;
    sqlx::query(
        "INSERT INTO extension_credentials (installation_id, key) VALUES ($1, $2) ON CONFLICT DO NOTHING",
    )
    .bind(installation)
    .bind(key)
    .execute(&mut *tx)
    .await
    .map_err(|_| UNAVAILABLE)?;
    // The lock: whoever gets here second finds what the first one renewed.
    let row: Stored = sqlx::query_as(
        "SELECT access_enc, refresh_enc, expires_at, status FROM extension_credentials
          WHERE installation_id = $1 AND key = $2 FOR UPDATE",
    )
    .bind(installation)
    .bind(key)
    .fetch_one(&mut *tx)
    .await
    .map_err(|_| UNAVAILABLE)?;
    if !force {
        if row.3 == "needs_connect" {
            return Err(NEEDS_CONNECT);
        }
        if let Some(t) = usable(&row, enc, installation, key) {
            return Ok(t);
        }
    }
    let stored_refresh = row
        .1
        .as_deref()
        .and_then(|r| runtime::open_token(enc, installation, key, "refresh", r));
    let params: Vec<(&str, String)> = match ctx.cred.grant.as_str() {
        "client_credentials" => vec![("grant_type", "client_credentials".into())],
        // The first time the refresh token is the one the administrator entered; after that the one the
        // service last gave (a service may rotate it), until the administrator enters another.
        "refresh_token" | "authorization_code" => {
            let from_settings = ctx
                .cred
                .refresh_token
                .as_deref()
                .and_then(|k| ctx.text(k))
                .map(str::to_owned);
            match stored_refresh.or(from_settings) {
                Some(r) => vec![("grant_type", "refresh_token".into()), ("refresh_token", r)],
                None => return Err(NOT_CONNECTED),
            }
        }
        _ => return Err(UNAVAILABLE),
    };
    match ask(s, &ctx, params).await {
        Ok(got) => {
            let expires = Utc::now() + chrono::Duration::seconds(got.expires_in);
            let refresh = got
                .refresh
                .as_deref()
                .map(|r| runtime::seal_token(enc, installation, key, "refresh", r));
            sqlx::query(
                "UPDATE extension_credentials
                    SET access_enc = $3, refresh_enc = COALESCE($4, refresh_enc), expires_at = $5,
                        status = 'ok', last_error = NULL, connected_at = COALESCE(connected_at, now()), updated_at = now()
                  WHERE installation_id = $1 AND key = $2",
            )
            .bind(installation)
            .bind(key)
            .bind(runtime::seal_token(enc, installation, key, "access", &got.access))
            .bind(refresh)
            .bind(expires)
            .execute(&mut *tx)
            .await
            .map_err(|_| UNAVAILABLE)?;
            tx.commit().await.map_err(|_| UNAVAILABLE)?;
            audit(s, actor, &ctx, "renewed", json!({})).await;
            Ok(got.access)
        }
        Err(Refused::Grant(code)) => {
            sqlx::query(
                "UPDATE extension_credentials SET status = 'needs_connect', last_error = $3, access_enc = NULL, updated_at = now()
                  WHERE installation_id = $1 AND key = $2",
            )
            .bind(installation)
            .bind(key)
            .bind(&code)
            .execute(&mut *tx)
            .await
            .map_err(|_| UNAVAILABLE)?;
            tx.commit().await.map_err(|_| UNAVAILABLE)?;
            // Told once, when it happens, and only for what no administrator is watching: a check or a
            // sign-in they started shows its result to them.
            let told = if row.3 != "needs_connect" && actor.is_none() {
                tell_administrators(s, &ctx, &code).await
            } else {
                0
            };
            audit(
                s,
                actor,
                &ctx,
                "refused",
                json!({"error": code, "mailed": told}),
            )
            .await;
            Err(NEEDS_CONNECT)
        }
        Err(Refused::Unavailable) => Err(UNAVAILABLE),
    }
}

/// Completes the sign-in in the browser: trades the code for tokens (with the PKCE verifier) and stores
/// them. The error is a short code for the administrator, never what the service said.
pub async fn exchange(
    s: &AppState,
    installation: Uuid,
    key: &str,
    code: &str,
    verifier: &str,
    actor: Uuid,
) -> Result<(), &'static str> {
    let enc = s.config.encryption_key.as_ref().ok_or(UNAVAILABLE)?;
    let ctx = context(s, installation, key)
        .await
        .ok_or("no such secret")?;
    if ctx.cred.grant != "authorization_code" {
        return Err(UNAVAILABLE);
    }
    let got = match ask(
        s,
        &ctx,
        vec![
            ("grant_type", "authorization_code".into()),
            ("code", code.to_owned()),
            ("redirect_uri", redirect_uri(s)),
            ("code_verifier", verifier.to_owned()),
        ],
    )
    .await
    {
        Ok(g) => g,
        Err(Refused::Grant(c)) => {
            audit(s, Some(actor), &ctx, "refused", json!({"error": c})).await;
            return Err(NEEDS_CONNECT);
        }
        Err(Refused::Unavailable) => return Err(UNAVAILABLE),
    };
    // A service that gives no refresh token can still be used until the token runs out.
    sqlx::query(
        "INSERT INTO extension_credentials (installation_id, key, access_enc, refresh_enc, expires_at, status, connected_at)
         VALUES ($1, $2, $3, $4, $5, 'ok', now())
         ON CONFLICT (installation_id, key) DO UPDATE
            SET access_enc = $3, refresh_enc = $4, expires_at = $5, status = 'ok', last_error = NULL,
                connected_at = now(), updated_at = now()",
    )
    .bind(installation)
    .bind(key)
    .bind(runtime::seal_token(enc, installation, key, "access", &got.access))
    .bind(got.refresh.as_deref().map(|r| runtime::seal_token(enc, installation, key, "refresh", r)))
    .bind(Utc::now() + chrono::Duration::seconds(got.expires_in))
    .execute(&s.db)
    .await
    .map_err(|_| UNAVAILABLE)?;
    audit(s, Some(actor), &ctx, "connected", json!({})).await;
    Ok(())
}

/// Forgets the tokens of `keys` (all of the installation's credentials if empty): after a change of the
/// settings they were obtained with, or when the administrator disconnects.
pub async fn forget(s: &AppState, installation: Uuid, keys: &[String]) -> Result<u64, sqlx::Error> {
    let n = if keys.is_empty() {
        sqlx::query("DELETE FROM extension_credentials WHERE installation_id = $1")
            .bind(installation)
            .execute(&s.db)
            .await?
    } else {
        sqlx::query(
            "DELETE FROM extension_credentials WHERE installation_id = $1 AND key = ANY($2)",
        )
        .bind(installation)
        .bind(keys)
        .execute(&s.db)
        .await?
    };
    Ok(n.rows_affected())
}
