//! Calls from work to an app that runs its own server (`runtime.type` `http`).
//!
//! Every request is signed as `signing.md` says: `X-Work-Install`, `X-Work-Timestamp` and
//! `X-Work-Signature: sha256=<hex HMAC-SHA256 of "<timestamp>.<body>">` with the secret of the
//! installation, which is stored encrypted and shown to the app once, by the `installed` call. The
//! person on whose behalf a call is made is part of the signed body, never a loose header.
//!
//! The target passes the same address checks as everything else work fetches (https, no credentials,
//! no private address unless the administrator agreed for this app), the connection goes to the
//! address that was checked, redirects are not followed (the signature must not travel on), and the
//! answer is capped.

use std::{collections::BTreeMap, time::Duration};

use hmac::{Hmac, KeyInit, Mac};
use serde_json::Value;
use sha2::Sha256;
use uuid::Uuid;

use super::{
    manifest::{Manifest, RuntimeType},
    outbound, ExtError,
};
use crate::{
    security::auth::os_random,
    services::integrations::{decrypt, encrypt},
    state::AppState,
};

const TIMEOUT: Duration = Duration::from_secs(10);
/// What an app may answer with.
pub const MAX_ANSWER: usize = 1024 * 1024;
/// What a call may carry to an app.
pub const MAX_REQUEST: usize = 1024 * 1024;

fn fail(msg: impl Into<String>) -> ExtError {
    ExtError::Fetch(msg.into())
}

/// A new secret for an installation: 32 random bytes, hex.
pub fn new_secret() -> String {
    let mut b = [0u8; 32];
    os_random(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn seal_secret(key: &[u8; 32], installation: Uuid, secret: &str) -> Vec<u8> {
    encrypt(key, &aad(installation, b"secret"), secret.as_bytes())
}

pub fn open_secret(key: &[u8; 32], installation: Uuid, sealed: &[u8]) -> Option<String> {
    String::from_utf8(decrypt(key, &aad(installation, b"secret"), sealed)?).ok()
}

pub fn seal_settings(key: &[u8; 32], installation: Uuid, v: &BTreeMap<String, Value>) -> Vec<u8> {
    encrypt(
        key,
        &aad(installation, b"settings"),
        &serde_json::to_vec(v).unwrap_or_default(),
    )
}

pub fn open_settings(key: &[u8; 32], installation: Uuid, sealed: &[u8]) -> BTreeMap<String, Value> {
    decrypt(key, &aad(installation, b"settings"), sealed)
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// A token of a credential, bound to the installation, the credential and the kind of token, so it cannot
/// be moved to another place.
pub fn seal_token(
    key: &[u8; 32],
    installation: Uuid,
    credential: &str,
    kind: &str,
    token: &str,
) -> Vec<u8> {
    encrypt(
        key,
        &token_aad(installation, credential, kind),
        token.as_bytes(),
    )
}

pub fn open_token(
    key: &[u8; 32],
    installation: Uuid,
    credential: &str,
    kind: &str,
    sealed: &[u8],
) -> Option<String> {
    String::from_utf8(decrypt(
        key,
        &token_aad(installation, credential, kind),
        sealed,
    )?)
    .ok()
}

fn token_aad(installation: Uuid, credential: &str, kind: &str) -> Vec<u8> {
    aad(
        installation,
        format!("credential:{credential}:{kind}").as_bytes(),
    )
}

/// What a sealed value is bound to, so one installation's secret cannot be moved into another's row.
fn aad(installation: Uuid, what: &[u8]) -> Vec<u8> {
    let mut a = installation.as_bytes().to_vec();
    a.extend_from_slice(what);
    a
}

/// `sha256=<hex>` over `"<timestamp>.<body>"`.
pub fn sign(secret: &str, timestamp: i64, body: &[u8]) -> String {
    let mut m = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("any key length");
    m.update(timestamp.to_string().as_bytes());
    m.update(b".");
    m.update(body);
    let tag = m.finalize().into_bytes();
    format!(
        "sha256={}",
        tag.iter().map(|x| format!("{x:02x}")).collect::<String>()
    )
}

/// The address work calls for `path`: the base URL (a `{{settings.key}}` reference is replaced by the
/// setting), then, for calls on behalf of a page, the prefix of the app's pages, then the path.
/// Lifecycle calls go to the path the manifest names, without the prefix.
pub fn target(
    manifest: &Manifest,
    settings: &BTreeMap<String, Value>,
    path: &str,
    prefixed: bool,
) -> Result<String, ExtError> {
    let (RuntimeType::Http, Some(h)) = (manifest.runtime.kind, &manifest.runtime.http) else {
        return Err(fail("this app does not run a server"));
    };
    let base = match h
        .base_url
        .strip_prefix("{{settings.")
        .and_then(|r| r.strip_suffix("}}"))
    {
        Some(key) => settings
            .get(key)
            .and_then(Value::as_str)
            .filter(|v| !v.is_empty())
            .ok_or_else(|| fail("the address of the app's server is not set"))?
            .to_owned(),
        None => h.base_url.clone(),
    };
    let prefix = if prefixed {
        h.ui_path_prefix.as_deref().unwrap_or("/ui")
    } else {
        ""
    };
    Ok(format!("{}{}{}", base.trim_end_matches('/'), prefix, path))
}

pub struct Answer {
    pub status: u16,
    pub body: Vec<u8>,
}

/// POST `body` to `url`, signed. The answer is whatever the app said, at most `MAX_ANSWER` bytes.
pub async fn post(
    s: &AppState,
    installation: Uuid,
    secret: &str,
    url: &str,
    body: Vec<u8>,
    allow_private: bool,
) -> Result<Answer, ExtError> {
    post_event(s, installation, secret, url, "", body, allow_private).await
}

/// Like `post`, naming the event in `X-Work-Event` (not part of what is signed: the body names it too).
pub async fn post_event(
    s: &AppState,
    installation: Uuid,
    secret: &str,
    url: &str,
    event: &str,
    body: Vec<u8>,
    allow_private: bool,
) -> Result<Answer, ExtError> {
    if body.len() > MAX_REQUEST {
        return Err(fail("the request is too large"));
    }
    let ts = chrono::Utc::now().timestamp();
    let mut headers = vec![
        ("content-type".to_owned(), "application/json".to_owned()),
        ("x-work-install".to_owned(), installation.to_string()),
        ("x-work-timestamp".to_owned(), ts.to_string()),
        ("x-work-signature".to_owned(), sign(secret, ts, &body)),
    ];
    if !event.is_empty() {
        headers.push(("x-work-event".to_owned(), event.to_owned()));
    }
    let reply = outbound::send(outbound::Outgoing {
        method: reqwest::Method::POST,
        url,
        headers,
        body,
        allow_http: s.config.extensions_allow_http,
        allow_private,
        timeout: TIMEOUT,
        max_answer: MAX_ANSWER,
        user_agent: "work-extensions/1",
        keep_headers: &[],
    })
    .await
    .map_err(|e| match e {
        outbound::SendError::Refused(m) | outbound::SendError::Failed(m) => {
            ExtError::Fetch(format!("the app did not answer: {m}"))
        }
        outbound::SendError::TimedOut => ExtError::Fetch("the app did not answer in time".into()),
    })?;
    Ok(Answer {
        status: reply.status,
        body: reply.body,
    })
}

/// A path an app is called under: relative, plain segments, nothing that climbs or escapes.
pub fn valid_call_path(p: &str) -> bool {
    p.starts_with('/')
        && !p.starts_with("//")
        && p.len() <= 500
        && p.is_ascii()
        && !p
            .chars()
            .any(|c| c.is_ascii_control() || matches!(c, '?' | '#' | '%' | '\\' | ':' | ' '))
        && p[1..].split('/').all(|s| s != "." && s != "..")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_signature_covers_time_and_body() {
        let a = sign("s3cret", 1000, b"{}");
        assert!(a.starts_with("sha256="));
        assert_eq!(a.len(), 7 + 64);
        assert_eq!(a, sign("s3cret", 1000, b"{}"));
        assert_ne!(a, sign("s3cret", 1001, b"{}"));
        assert_ne!(a, sign("s3cret", 1000, b"{ }"));
        assert_ne!(a, sign("other", 1000, b"{}"));
    }

    #[test]
    fn a_sealed_secret_belongs_to_its_installation() {
        let key = [7u8; 32];
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let sealed = seal_secret(&key, a, "abc");
        assert_eq!(open_secret(&key, a, &sealed).as_deref(), Some("abc"));
        assert_eq!(open_secret(&key, b, &sealed), None);
        assert_ne!(sealed, seal_secret(&key, a, "abc"));
        let mut m = BTreeMap::new();
        m.insert("token".to_owned(), Value::String("t".into()));
        let s = seal_settings(&key, a, &m);
        assert_eq!(open_settings(&key, a, &s), m);
        assert!(open_settings(&key, b, &s).is_empty());
    }

    #[test]
    fn secrets_are_long_and_different() {
        let (a, b) = (new_secret(), new_secret());
        assert_eq!(a.len(), 64);
        assert_ne!(a, b);
    }

    #[test]
    fn call_paths_stay_inside() {
        for ok in ["/", "/issues", "/a/b-c_d.e/1"] {
            assert!(valid_call_path(ok), "{ok}");
        }
        for bad in [
            "",
            "x",
            "//evil",
            "/a/../b",
            "/a/./b",
            "/a?x",
            "/a#x",
            "/a%2e",
            "/a\\b",
            "/http://x",
            "/a b",
            "/\u{e9}",
        ] {
            assert!(!valid_call_path(bad), "{bad:?}");
        }
    }
}
