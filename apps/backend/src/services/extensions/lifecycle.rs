//! Telling an app what the administrator did with it: it was set up (`installed`), switched on
//! (`enabled`) or off (`disabled`), or is about to be removed (`uninstalled`). An app with a server gets a
//! signed POST at the path it named in `runtime.http.lifecycle`; a module is called with the same JSON and
//! lists what it wants in `runtime.wasm.lifecycle`. One that did not ask is not called.
//!
//! Rules that hold for every call:
//! * Only an administrator's action starts one. Work switching an app off by itself (a server that does
//!   not take events, a repository that revoked a package) does not: the code of a package that was
//!   revoked is never run, and an app that is failing is not asked to cooperate.
//! * A call never blocks what the administrator wanted. `installed` is the one exception, because it is
//!   what setting up (connecting) means: its answer decides whether the app is connected. The others
//!   report an outcome for the audit log and nothing else.
//! * A server is called only once it is connected (it does not know the secret before). `uninstalled`
//!   is sent before the installation is deleted, while its settings and secrets still exist, so a module
//!   can sign out of an outside service. An app that is switched off still gets it (it is cleanup).
//! * The body is small: `{event, installation, app, version}`, and `deleteData` for `uninstalled`. The
//!   secret is in the body of an HTTP app's `installed` call and nowhere else; a module never gets one.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use uuid::Uuid;

use super::{
    manifest::{Manifest, RuntimeType},
    module::{self, Start, Target},
    runtime,
    wasm::WasmError,
};
use crate::state::AppState;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Which {
    Installed,
    Enabled,
    Disabled,
    Uninstalled,
}

impl Which {
    pub fn name(self) -> &'static str {
        match self {
            Which::Installed => "installed",
            Which::Enabled => "enabled",
            Which::Disabled => "disabled",
            Which::Uninstalled => "uninstalled",
        }
    }
}

/// What came of a call.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The app answered with a 2xx.
    Done,
    /// Nothing was sent, and why.
    Skipped(&'static str),
    /// It was sent and did not work, and why.
    Failed(String),
}

impl Outcome {
    /// For the audit log: no values, only what happened.
    pub fn label(&self) -> String {
        match self {
            Outcome::Done => "done".to_owned(),
            Outcome::Skipped(why) => format!("skipped: {why}"),
            Outcome::Failed(why) => {
                format!("failed: {}", why.chars().take(200).collect::<String>())
            }
        }
    }
}

#[derive(sqlx::FromRow)]
struct Row {
    ext_id: String,
    status: String,
    manifest: Value,
    secret_enc: Option<Vec<u8>>,
    settings: Value,
    settings_enc: Option<Vec<u8>>,
    allow_private: bool,
    connected: bool,
    granted_scopes: Value,
    granted_egress: Value,
    sha256: String,
    storage_key: String,
}

/// Calls `which` on the app of `installation`, if it asked for it and the rules allow it.
pub async fn call(s: &AppState, installation: Uuid, which: Which) -> Outcome {
    send(s, installation, which, false).await
}

/// Tells the app it is about to be removed, and whether the administrator also deletes its data (in work's
/// storage; an app that keeps data of its own, outside work, should do the same).
pub async fn uninstalled(s: &AppState, installation: Uuid, delete_data: bool) -> Outcome {
    send(s, installation, Which::Uninstalled, delete_data).await
}

async fn send(s: &AppState, installation: Uuid, which: Which, delete_data: bool) -> Outcome {
    let row: Result<Option<Row>, _> = sqlx::query_as(
        "SELECT i.ext_id, i.status, p.manifest, i.secret_enc, i.settings, i.settings_enc, i.allow_private,
                i.connected_at IS NOT NULL AS connected, i.granted_scopes, i.granted_egress, p.sha256, p.storage_key
           FROM extension_installations i JOIN extension_packages p ON p.id = i.package_id WHERE i.id = $1",
    )
    .bind(installation)
    .fetch_optional(&s.db)
    .await;
    let row = match row {
        Ok(Some(r)) => r,
        Ok(None) => return Outcome::Skipped("no such app"),
        Err(e) => return Outcome::Failed(e.to_string()),
    };
    if row.status == "revoked" {
        return Outcome::Skipped("the package was revoked");
    }
    let manifest = match serde_json::to_vec(&row.manifest)
        .map_err(|e| e.to_string())
        .and_then(|b| Manifest::parse(&b).map_err(|e| e.to_string()))
    {
        Ok(m) => m,
        Err(e) => return Outcome::Failed(e),
    };
    if !manifest.declares_lifecycle(which.name()) {
        return Outcome::Skipped("the app did not ask for it");
    }
    let mut body = json!({
        "event": which.name(),
        "installation": installation,
        "app": row.ext_id,
        "version": manifest.version,
    });
    if which == Which::Uninstalled {
        body["deleteData"] = json!(delete_data);
    }
    match manifest.runtime.kind {
        RuntimeType::Http => to_server(s, installation, which, &row, &manifest, &mut body).await,
        RuntimeType::Wasm => to_module(s, installation, which, &row, &manifest, &body).await,
        RuntimeType::Ui => Outcome::Skipped("the app has no code to call"),
    }
}

fn judged(status: u16, which: Which) -> Outcome {
    if (200..300).contains(&status) {
        Outcome::Done
    } else {
        Outcome::Failed(format!(
            "the app answered {status} to the {} call",
            which.name()
        ))
    }
}

async fn to_server(
    s: &AppState,
    installation: Uuid,
    which: Which,
    row: &Row,
    manifest: &Manifest,
    body: &mut Value,
) -> Outcome {
    if !row.connected && which != Which::Installed {
        return Outcome::Skipped("the app is not connected");
    }
    let Some(key) = s.config.encryption_key.as_ref() else {
        return Outcome::Failed("no encryption key".to_owned());
    };
    let Some(secret) = row
        .secret_enc
        .as_deref()
        .and_then(|b| runtime::open_secret(key, installation, b))
    else {
        return Outcome::Failed("no secret".to_owned());
    };
    let mut values: BTreeMap<String, Value> =
        serde_json::from_value(row.settings.clone()).unwrap_or_default();
    if let Some(sealed) = &row.settings_enc {
        values.extend(runtime::open_settings(key, installation, sealed));
    }
    let Some(path) = manifest
        .runtime
        .http
        .as_ref()
        .and_then(|h| h.lifecycle.as_ref())
        .and_then(|l| l.get(which.name()))
    else {
        return Outcome::Skipped("the app did not ask for it");
    };
    let url = match runtime::target(manifest, &values, path, false) {
        Ok(u) => u,
        Err(e) => return Outcome::Failed(e.to_string()),
    };
    if which == Which::Installed {
        // The one call that carries the secret: it is how the server learns the key that signs every call.
        body["secret"] = json!(secret);
        body["workUrl"] = json!(s.config.frontend_url);
    }
    let bytes = match serde_json::to_vec(body) {
        Ok(b) => b,
        Err(e) => return Outcome::Failed(e.to_string()),
    };
    match runtime::post(s, installation, &secret, &url, bytes, row.allow_private).await {
        Ok(a) => judged(a.status, which),
        Err(e) => Outcome::Failed(e.to_string()),
    }
}

async fn to_module(
    s: &AppState,
    installation: Uuid,
    which: Which,
    row: &Row,
    manifest: &Manifest,
    body: &Value,
) -> Outcome {
    let t = Target {
        installation,
        ext_id: &row.ext_id,
        manifest,
        sha256: &row.sha256,
        storage_key: &row.storage_key,
        granted_scopes: &row.granted_scopes,
        granted_egress: &row.granted_egress,
        settings: &row.settings,
        settings_enc: row.settings_enc.as_deref(),
    };
    match module::run(s, &t, body, Start::Lifecycle).await {
        Ok(answer) => judged(answer["status"].as_u64().unwrap_or(0) as u16, which),
        Err(WasmError::Busy) => Outcome::Failed("the instance was busy".to_owned()),
        Err(e) => Outcome::Failed(e.to_string()),
    }
}
