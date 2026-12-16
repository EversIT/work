//! Running the module of an app for one call: a person's call on a page, an event, a call from outside.
//! One place loads the package (and checks it is the one that was signed), splits the settings into
//! what a module may read and what it may only use, and starts the call, so that the three ways in
//! cannot drift apart.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};

use serde_json::Value;
use uuid::Uuid;

use super::{
    host_api::Person,
    manifest::Manifest,
    runtime,
    wasm::{Caller, Limits, WasmError},
};
use crate::state::AppState;

/// What is needed to run an installation's module.
pub struct Target<'a> {
    pub installation: Uuid,
    pub ext_id: &'a str,
    pub manifest: &'a Manifest,
    pub sha256: &'a str,
    pub storage_key: &'a str,
    pub granted_scopes: &'a Value,
    pub granted_egress: &'a Value,
    pub settings: &'a Value,
    pub settings_enc: Option<&'a [u8]>,
}

/// Where a call comes from. A person is on a page; everything else has nobody behind it.
pub enum Start {
    Person(Person),
    Event,
    Hook,
    /// The administrator installed, switched on or off, or removed the app: work tells it.
    Lifecycle,
}

impl Start {
    fn trigger(&self) -> &'static str {
        match self {
            Start::Person(_) => "call",
            Start::Event => "event",
            Start::Hook => "hook",
            Start::Lifecycle => "lifecycle",
        }
    }
}

type Plain = BTreeMap<String, Value>;
type Secret = BTreeMap<String, String>;

/// The keys of the secrets whose time has run out. Such a secret is not used any more, not even for a
/// request that would still be accepted: the administrator set the time to say it must not be.
pub fn expired_keys(expires: &Value, now: DateTime<Utc>) -> BTreeSet<String> {
    expires
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, v)| {
            v.as_str()
                .and_then(|t| DateTime::parse_from_rfc3339(t).ok())
                .is_some_and(|t| t <= now)
        })
        .map(|(k, _)| k.clone())
        .collect()
}

/// Splits the settings: the plain ones (with their defaults) a module may read, the secret ones it may
/// only use, in a header of `fetch`, and the keys of secrets that have expired (those are not in the
/// second map). A secret needs the instance's key to be opened.
fn settings_of(
    s: &AppState,
    t: &Target<'_>,
    expired: &BTreeSet<String>,
) -> Result<(Plain, Secret), WasmError> {
    let mut values: Plain = serde_json::from_value(t.settings.clone()).unwrap_or_default();
    if let Some(sealed) = t.settings_enc {
        let key = s
            .config
            .encryption_key
            .as_ref()
            .ok_or_else(|| WasmError::Invalid("no encryption key for the secrets".into()))?;
        values.extend(runtime::open_settings(key, t.installation, sealed));
    }
    let (mut plain, mut secret) = (Plain::new(), Secret::new());
    for f in t.manifest.settings.iter().flatten() {
        if f.secret.unwrap_or(false) {
            if let Some(Value::String(v)) = values.get(&f.key) {
                if !expired.contains(&f.key) {
                    secret.insert(f.key.clone(), v.clone());
                }
            }
        } else if let Some(v) = values.get(&f.key).or(f.default.as_ref()) {
            plain.insert(f.key.clone(), v.clone());
        }
    }
    Ok((plain, secret))
}

/// Runs the module with `request` (the JSON it is called with) and returns what it answered.
/// What nobody waits for on a page (an event, a call from outside) runs in the background lane.
pub async fn run(
    s: &AppState,
    t: &Target<'_>,
    request: &Value,
    start: Start,
) -> Result<Value, WasmError> {
    let w = t
        .manifest
        .runtime
        .wasm
        .as_ref()
        .ok_or_else(|| WasmError::Invalid("the app does not run a module".into()))?;
    let limits = Limits::of(w.limits.as_ref());
    let component = match s.wasm.component_if_ready(t.sha256) {
        Some(c) => c,
        None => {
            // The bytes come from file storage; they must be the package the hash names.
            let key = t
                .storage_key
                .parse::<Uuid>()
                .map_err(|e| WasmError::Invalid(e.to_string()))?;
            let bytes = s
                .storage
                .get(key)
                .await
                .map_err(|e| WasmError::Invalid(format!("the package cannot be read: {e}")))?;
            if super::sign::sha256_hex(&bytes) != t.sha256 {
                return Err(WasmError::Invalid(
                    "a stored package does not match its hash".into(),
                ));
            }
            s.wasm.component(t.sha256, bytes, &w.module).await?
        }
    };
    let expires: Value =
        sqlx::query_scalar("SELECT secret_expires FROM extension_installations WHERE id = $1")
            .bind(t.installation)
            .fetch_optional(&s.db)
            .await
            .map_err(|e| WasmError::Invalid(e.to_string()))?
            .unwrap_or(Value::Null);
    let expired = expired_keys(&expires, Utc::now());
    let (settings, secrets) = settings_of(s, t, &expired)?;
    let trigger = start.trigger();
    let (person, background) = match start {
        Start::Person(p) => (Some(p), false),
        Start::Event | Start::Hook | Start::Lifecycle => (None, true),
    };
    let caller = Caller {
        state: s.clone(),
        person,
        trigger,
        installation: t.installation,
        ext_id: t.ext_id.to_owned(),
        version: t.manifest.version.clone(),
        granted: serde_json::from_value(t.granted_scopes.clone()).unwrap_or_default(),
        egress: serde_json::from_value(t.granted_egress.clone()).unwrap_or_default(),
        settings,
        secrets,
        expired,
        credentials: t
            .manifest
            .credentials
            .iter()
            .flatten()
            .map(|c| c.key.clone())
            .collect(),
        handle: tokio::runtime::Handle::current(),
    };
    let request = serde_json::to_vec(request).map_err(|e| WasmError::Invalid(e.to_string()))?;
    if background {
        s.wasm
            .call_in_background(component, request, limits, Some(caller))
            .await
    } else {
        s.wasm.call(component, request, limits, Some(caller)).await
    }
}
