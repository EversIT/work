//! `manifest.json` of a package (work-extension-sdk, schemas/manifest.schema.json, schema version 1).
//!
//! Parsed into closed types: an unknown field is an error, so a typo or a field of a newer schema is
//! never ignored silently. The rules the JSON Schema expresses with patterns are checked by hand here,
//! because the schema uses look-ahead that the `regex` crate does not do.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{invalid, ExtError};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Text {
    Plain(String),
    Localized(BTreeMap<String, String>),
}

impl Text {
    fn check(&self, what: &str) -> Result<(), ExtError> {
        self.check_up_to(what, 500)
    }

    /// The English text (or the plain one): for what is written to people in one language, such as mail.
    pub fn english(&self) -> &str {
        match self {
            Text::Plain(s) => s,
            Text::Localized(m) => m.get("en").map_or("", String::as_str),
        }
    }

    /// Like `check`, for a longer text (the details of an app).
    pub fn check_up_to(&self, what: &str, max: usize) -> Result<(), ExtError> {
        match self {
            Text::Plain(s) => check_len(s, 1, max, what),
            Text::Localized(m) => {
                if !m.contains_key("en") {
                    return Err(invalid(format!("{what} needs an English text")));
                }
                for (lang, s) in m {
                    if !valid_lang(lang) {
                        return Err(invalid(format!("{what}: `{lang}` is not a language tag")));
                    }
                    check_len(s, 1, max, what)?;
                }
                Ok(())
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Author {
    pub name: String,
    pub url: Option<String>,
    pub email: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Compatibility {
    pub work: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum RuntimeType {
    Ui,
    Http,
    Wasm,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct HttpRuntime {
    pub base_url: String,
    pub lifecycle: Option<BTreeMap<String, String>>,
    pub events_path: Option<String>,
    pub health_path: Option<String>,
    pub ui_path_prefix: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WasmRuntime {
    pub module: String,
    pub abi: Option<u32>,
    pub limits: Option<WasmLimits>,
    /// The lifecycle calls the module wants (`installed`, `enabled`, `disabled`, `uninstalled`). It is
    /// called with `{"event": "<name>", …}`; one that is not listed is not called.
    pub lifecycle: Option<Vec<String>>,
}

/// The lifecycle calls an app can ask for.
pub const LIFECYCLE_CALLS: [&str; 4] = ["installed", "enabled", "disabled", "uninstalled"];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WasmLimits {
    pub memory_mib: Option<u32>,
    pub timeout_ms: Option<u32>,
    pub fuel: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Runtime {
    #[serde(rename = "type")]
    pub kind: RuntimeType,
    pub http: Option<HttpRuntime>,
    pub wasm: Option<WasmRuntime>,
    pub ui: Option<BTreeMap<String, Value>>,
}

/// What an app may be allowed to do. The names are the ones in the manifest.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Scope {
    #[serde(rename = "read:project")]
    ReadProject,
    #[serde(rename = "read:issue")]
    ReadIssue,
    #[serde(rename = "write:issue")]
    WriteIssue,
    #[serde(rename = "read:comment")]
    ReadComment,
    #[serde(rename = "write:comment")]
    WriteComment,
    #[serde(rename = "read:user")]
    ReadUser,
    #[serde(rename = "read:workspace")]
    ReadWorkspace,
    #[serde(rename = "read:wiki")]
    ReadWiki,
    #[serde(rename = "write:wiki")]
    WriteWiki,
    #[serde(rename = "read:asset")]
    ReadAsset,
    #[serde(rename = "write:asset")]
    WriteAsset,
    #[serde(rename = "storage:own")]
    StorageOwn,
    #[serde(rename = "events:receive")]
    EventsReceive,
    #[serde(rename = "automation:action")]
    AutomationAction,
    #[serde(rename = "ui:contribute")]
    UiContribute,
    #[serde(rename = "network:egress")]
    NetworkEgress,
    /// Receive calls from outside work, forwarded to the app's server (`contributes.endpoints`).
    #[serde(rename = "network:inbound")]
    NetworkInbound,
    /// Act, where no person is present (an event, a hook, a lifecycle call), as an account of the app's own that
    /// an administrator has added to the projects it may work in. Needs a module.
    #[serde(rename = "identity:service")]
    IdentityService,
}

impl Scope {
    pub fn as_str(self) -> String {
        serde_json::to_value(self)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScopeGrant {
    pub scope: Scope,
    pub reason: Text,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Page {
    pub id: String,
    pub title: Text,
    pub icon: Option<String>,
    pub entry: String,
    pub height: Option<u32>,
    pub when: Option<When>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct When {
    pub issue_types: Option<Vec<String>>,
    pub project_kinds: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Action {
    pub id: String,
    pub title: Text,
    pub entry: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AutomationInput {
    pub key: String,
    pub label: Text,
    #[serde(rename = "type")]
    pub kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AutomationAction {
    pub id: String,
    pub title: Text,
    pub inputs: Option<Vec<AutomationInput>>,
}

/// An address on work that is forwarded to the app's server: `POST /api/v1/apps/<installation>/hooks/<name>`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Endpoint {
    pub name: String,
    /// Where on the app's server (`runtime.http.baseUrl`) it is forwarded to.
    pub path: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Contributes {
    pub issue_panels: Option<Vec<Page>>,
    pub issue_actions: Option<Vec<Action>>,
    pub project_pages: Option<Vec<Page>>,
    pub admin_pages: Option<Vec<Page>>,
    pub user_pages: Option<Vec<Page>>,
    pub automation_actions: Option<Vec<AutomationAction>>,
    pub events: Option<Vec<String>>,
    pub endpoints: Option<Vec<Endpoint>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Setting {
    pub key: String,
    pub label: Text,
    #[serde(rename = "type")]
    pub kind: String,
    pub required: Option<bool>,
    pub secret: Option<bool>,
    pub default: Option<Value>,
    pub options: Option<Vec<String>>,
    pub help: Option<Text>,
}

/// A token work obtains for the app from a service and renews itself. A module names it in a header of
/// `fetch` as it names a secret setting (`secret.<key>`) and never sees the token.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Credential {
    /// How a module names it; it must not be the key of a setting.
    pub key: String,
    pub label: Text,
    /// `client_credentials` (no person involved), `refresh_token` (the administrator enters a refresh
    /// token) or `authorization_code` (the administrator signs in to the service in the browser).
    pub grant: String,
    /// Where tokens are asked for. Its origin must be one the app asks to reach (`egress`).
    pub token_url: String,
    /// Where the browser is sent to sign in (`authorization_code`).
    pub authorize_url: Option<String>,
    pub scopes: Option<Vec<String>>,
    /// The key of a setting that holds the client id.
    pub client_id: String,
    /// The key of a secret setting that holds the client secret. Left out for a public client.
    pub client_secret: Option<String>,
    /// The key of a secret setting that holds the refresh token (`refresh_token`).
    pub refresh_token: Option<String>,
    /// How the client signs in at the token address: `body` (default) or `basic`.
    pub client_auth: Option<String>,
}

pub const MAX_CREDENTIALS: usize = 5;

/// A picture of the app for its page in the marketplace.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Screenshot {
    /// A `.png`, `.jpg` or `.webp` file in the package.
    pub path: String,
    /// What the picture shows, for people who cannot see it.
    pub alt: Text,
}

/// What the marketplace shows besides the short description. It is part of the signed package, so a
/// repository or something on the way cannot change what an app says about itself.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Listing {
    /// A longer description: paragraphs and `- ` lists, no markup.
    pub details: Option<Text>,
    pub screenshots: Option<Vec<Screenshot>>,
    pub support: Option<String>,
    pub privacy: Option<String>,
}

pub const MAX_SCREENSHOTS: usize = 8;
pub const MAX_DETAILS: usize = 8000;
/// A picture is shown to an administrator over the network: small and plain.
pub const MAX_IMAGE_BYTES: u64 = 2 * 1024 * 1024;

pub fn is_image_path(p: &str) -> bool {
    let p = p.to_ascii_lowercase();
    [".png", ".jpg", ".jpeg", ".webp"]
        .iter()
        .any(|e| p.ends_with(e))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct StorageNeed {
    pub quota_ki_b: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Manifest {
    #[serde(rename = "$schema")]
    pub schema: Option<String>,
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: Text,
    pub author: Author,
    pub license: String,
    pub homepage: Option<String>,
    pub source: Option<String>,
    pub icon: Option<String>,
    pub categories: Option<Vec<String>>,
    pub listing: Option<Listing>,
    pub compatibility: Compatibility,
    pub runtime: Runtime,
    pub scopes: Option<Vec<ScopeGrant>>,
    pub egress: Option<Vec<String>>,
    pub contributes: Option<Contributes>,
    pub settings: Option<Vec<Setting>>,
    pub credentials: Option<Vec<Credential>>,
    pub storage: Option<StorageNeed>,
    pub data_on_uninstall: Option<String>,
    pub i18n: Option<BTreeMap<String, String>>,
}

// ---- checks ------------------------------------------------------------------------------------

fn check_len(s: &str, min: usize, max: usize, what: &str) -> Result<(), ExtError> {
    let n = s.chars().count();
    if n < min || n > max {
        return Err(invalid(format!("{what} must be {min} to {max} characters")));
    }
    Ok(())
}

fn valid_lang(s: &str) -> bool {
    let b = s.as_bytes();
    match b.len() {
        2 => b.iter().all(u8::is_ascii_lowercase),
        5 => {
            b[..2].iter().all(u8::is_ascii_lowercase)
                && b[2] == b'-'
                && b[3..].iter().all(u8::is_ascii_uppercase)
        }
        _ => false,
    }
}

/// `com.example.hello-panel`: at least three dot-separated parts, lower case, at most 100 characters.
pub fn valid_id(id: &str) -> bool {
    if id.len() > 100 {
        return false;
    }
    let parts: Vec<&str> = id.split('.').collect();
    parts.len() >= 3
        && parts.iter().enumerate().all(|(i, p)| {
            let mut c = p.chars();
            c.next().is_some_and(|f| f.is_ascii_lowercase())
                && c.all(|x| x.is_ascii_lowercase() || x.is_ascii_digit() || (i > 0 && x == '-'))
        })
}

/// A path inside a package: relative, no `..`, only `A-Za-z0-9._/-`, at most 200 characters.
pub fn valid_path(p: &str) -> bool {
    !p.is_empty()
        && p.len() <= 200
        && !p.starts_with('/')
        && p.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '-'))
        && !p.split('/').any(|s| s == ".." || s.is_empty())
}

fn simple_id(s: &str) -> bool {
    let mut c = s.chars();
    s.len() <= 40
        && c.next().is_some_and(|f| f.is_ascii_lowercase())
        && c.all(|x| x.is_ascii_lowercase() || x.is_ascii_digit() || x == '-')
}

fn https_url(s: &str) -> bool {
    url::Url::parse(s).is_ok_and(|u| u.scheme() == "https" && u.host_str().is_some())
}

/// The semver range of work versions, written as npm does: comparators separated by spaces
/// (`>=0.1.0 <0.3.0`), each without a space inside. The `semver` crate wants commas.
pub fn parse_range(range: &str) -> Result<semver::VersionReq, ExtError> {
    let tokens: Vec<&str> = range.split_whitespace().collect();
    if tokens.is_empty() || tokens.len() > 6 || range.len() > 60 {
        return Err(invalid("compatibility.work is not a version range"));
    }
    semver::VersionReq::parse(&tokens.join(", ")).map_err(|_| {
        invalid(format!(
            "`{range}` is not a version range (write `>=0.1.0 <0.3.0`)"
        ))
    })
}

/// Does the running version satisfy `range`? Builds that are not releases (`dev`) satisfy everything,
/// so development setups can try any app.
pub fn compatible(range: &str, running: &str) -> Result<bool, ExtError> {
    let req = parse_range(range)?;
    let v = running.strip_prefix('v').unwrap_or(running);
    match semver::Version::parse(v) {
        // A pre-release of the running version is compared as the release it leads to.
        Ok(mut ver) => {
            ver.pre = semver::Prerelease::EMPTY;
            ver.build = semver::BuildMetadata::EMPTY;
            Ok(req.matches(&ver))
        }
        Err(_) => Ok(true),
    }
}

impl Manifest {
    /// Does the app ask to be called when `call` (`installed`, `enabled`, `disabled`, `uninstalled`)
    /// happens? A server names a path for it, a module lists it.
    pub fn declares_lifecycle(&self, call: &str) -> bool {
        match self.runtime.kind {
            RuntimeType::Http => self
                .runtime
                .http
                .as_ref()
                .and_then(|h| h.lifecycle.as_ref())
                .is_some_and(|l| l.contains_key(call)),
            RuntimeType::Wasm => self
                .runtime
                .wasm
                .as_ref()
                .and_then(|w| w.lifecycle.as_ref())
                .is_some_and(|l| l.iter().any(|c| c == call)),
            RuntimeType::Ui => false,
        }
    }
    pub fn parse(bytes: &[u8]) -> Result<Self, ExtError> {
        if bytes.len() > 256 * 1024 {
            return Err(invalid("manifest.json is larger than 256 KiB"));
        }
        let m: Manifest =
            serde_json::from_slice(bytes).map_err(|e| invalid(format!("manifest.json: {e}")))?;
        m.validate()?;
        Ok(m)
    }

    /// What the administrator is asked to approve, in a stable order.
    pub fn scope_set(&self) -> BTreeSet<Scope> {
        self.scopes.iter().flatten().map(|g| g.scope).collect()
    }

    pub fn egress_set(&self) -> BTreeSet<String> {
        self.egress.iter().flatten().cloned().collect()
    }

    /// Credentials: what they refer to must exist and be fit for the job, and the service must be one the
    /// administrator is asked to approve (it is in `egress`), so a token request never goes anywhere else.
    fn check_credentials(&self, network: bool) -> Result<(), ExtError> {
        let list = self.credentials.as_deref().unwrap_or_default();
        if list.is_empty() {
            return Ok(());
        }
        if list.len() > MAX_CREDENTIALS {
            return Err(invalid(format!("at most {MAX_CREDENTIALS} credentials")));
        }
        if self.runtime.kind != RuntimeType::Wasm {
            return Err(invalid("credentials are for an app that runs a module"));
        }
        if !network {
            return Err(invalid("credentials need the scope network:egress"));
        }
        let setting = |k: &str| self.settings.iter().flatten().find(|s| s.key == k);
        let secret_setting = |k: &str, what: &str, cred: &str| match setting(k) {
            Some(s) if s.secret.unwrap_or(false) => Ok(()),
            _ => Err(invalid(format!(
                "credential `{cred}`: {what} must name a secret setting"
            ))),
        };
        let mut seen = BTreeSet::new();
        for c in list {
            let mut ch = c.key.chars();
            let ok = c.key.len() <= 40
                && ch.next().is_some_and(|f| f.is_ascii_lowercase())
                && ch.all(|x| x.is_ascii_alphanumeric());
            if !ok || !seen.insert(&c.key) || setting(&c.key).is_some() {
                return Err(invalid(format!(
                    "credential key `{}` is invalid, repeated or the key of a setting",
                    c.key
                )));
            }
            c.label.check("a credential label")?;
            let egress: Vec<String> = self.egress_set().into_iter().collect();
            for (what, u) in [
                ("tokenUrl", Some(&c.token_url)),
                ("authorizeUrl", c.authorize_url.as_ref()),
            ] {
                if u.is_some_and(|u| !https_url(u) || u.len() > 500) {
                    return Err(invalid(format!(
                        "credential `{}`: {what} must be an https address",
                        c.key
                    )));
                }
            }
            let token = url::Url::parse(&c.token_url)
                .map_err(|_| invalid(format!("credential `{}`: tokenUrl is invalid", c.key)))?;
            if !super::egress::origin_allowed(&token, &egress, false) {
                return Err(invalid(format!(
                    "credential `{}`: the origin of tokenUrl must be listed in egress",
                    c.key
                )));
            }
            if c.client_auth
                .as_deref()
                .is_some_and(|a| !matches!(a, "body" | "basic"))
            {
                return Err(invalid(format!(
                    "credential `{}`: clientAuth is body or basic",
                    c.key
                )));
            }
            let scopes = c.scopes.as_deref().unwrap_or_default();
            if scopes.len() > 20
                || scopes.iter().any(|s| {
                    s.is_empty() || s.len() > 100 || !s.bytes().all(|b| b.is_ascii_graphic())
                })
            {
                return Err(invalid(format!(
                    "credential `{}`: scopes are at most 20 words without spaces",
                    c.key
                )));
            }
            match setting(&c.client_id) {
                Some(s) if s.kind == "string" => {}
                _ => {
                    return Err(invalid(format!(
                        "credential `{}`: clientId must name a setting of type string",
                        c.key
                    )))
                }
            }
            if let Some(k) = &c.client_secret {
                secret_setting(k, "clientSecret", &c.key)?;
            }
            match c.grant.as_str() {
                "client_credentials" => {
                    if c.client_secret.is_none() {
                        return Err(invalid(format!(
                            "credential `{}`: client_credentials needs a clientSecret",
                            c.key
                        )));
                    }
                    if c.authorize_url.is_some() || c.refresh_token.is_some() {
                        return Err(invalid(format!(
                            "credential `{}`: client_credentials has no authorizeUrl or refreshToken",
                            c.key
                        )));
                    }
                }
                "refresh_token" => {
                    let k = c.refresh_token.as_deref().ok_or_else(|| {
                        invalid(format!("credential `{}`: refresh_token needs refreshToken", c.key))
                    })?;
                    secret_setting(k, "refreshToken", &c.key)?;
                    if c.authorize_url.is_some() {
                        return Err(invalid(format!(
                            "credential `{}`: refresh_token has no authorizeUrl",
                            c.key
                        )));
                    }
                }
                "authorization_code" => {
                    if c.authorize_url.is_none() {
                        return Err(invalid(format!(
                            "credential `{}`: authorization_code needs authorizeUrl",
                            c.key
                        )));
                    }
                    if c.refresh_token.is_some() {
                        return Err(invalid(format!(
                            "credential `{}`: authorization_code gets its refresh token from the service",
                            c.key
                        )));
                    }
                }
                _ => {
                    return Err(invalid(format!(
                        "credential `{}`: grant is client_credentials, refresh_token or authorization_code",
                        c.key
                    )))
                }
            }
        }
        Ok(())
    }

    pub fn screenshot_paths(&self) -> impl Iterator<Item = &str> {
        self.listing
            .iter()
            .flat_map(|l| l.screenshots.iter().flatten())
            .map(|s| s.path.as_str())
    }

    /// Every package path the manifest refers to.
    pub fn referenced_paths(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        out.extend(self.icon.as_deref());
        out.extend(self.screenshot_paths());
        if let Some(w) = &self.runtime.wasm {
            out.push(&w.module);
        }
        out.extend(self.i18n.iter().flatten().map(|(_, p)| p.as_str()));
        if let Some(c) = &self.contributes {
            for pages in [
                &c.issue_panels,
                &c.project_pages,
                &c.admin_pages,
                &c.user_pages,
            ]
            .into_iter()
            .flatten()
            {
                for p in pages {
                    out.push(&p.entry);
                    out.extend(p.icon.as_deref());
                }
            }
            for a in c.issue_actions.iter().flatten() {
                out.extend(a.entry.as_deref());
            }
        }
        out
    }

    fn validate(&self) -> Result<(), ExtError> {
        if self.schema_version != 1 {
            return Err(invalid(format!(
                "schemaVersion {} is not supported",
                self.schema_version
            )));
        }
        if !valid_id(&self.id) {
            return Err(invalid(
                "id must be reverse DNS in lower case, such as com.example.tracker",
            ));
        }
        check_len(&self.name, 1, 80, "name")?;
        semver::Version::parse(&self.version)
            .map_err(|_| invalid("version is not a semantic version"))?;
        self.description.check("description")?;
        check_len(&self.author.name, 1, 80, "author.name")?;
        for (what, u) in [
            ("author.url", &self.author.url),
            ("homepage", &self.homepage),
            ("source", &self.source),
        ] {
            if u.as_deref().is_some_and(|u| !https_url(u)) {
                return Err(invalid(format!("{what} must be an https address")));
            }
        }
        check_len(&self.license, 1, 60, "license")?;
        parse_range(&self.compatibility.work)?;
        if self.categories.as_ref().is_some_and(|c| c.len() > 5) {
            return Err(invalid("at most 5 categories"));
        }
        if let Some(l) = &self.listing {
            if let Some(d) = &l.details {
                d.check_up_to("listing.details", MAX_DETAILS)?;
            }
            for (what, u) in [
                ("listing.support", &l.support),
                ("listing.privacy", &l.privacy),
            ] {
                if u.as_deref().is_some_and(|u| !https_url(u)) {
                    return Err(invalid(format!("{what} must be an https address")));
                }
            }
            let shots = l.screenshots.as_deref().unwrap_or_default();
            if shots.len() > MAX_SCREENSHOTS {
                return Err(invalid(format!("at most {MAX_SCREENSHOTS} screenshots")));
            }
            for s in shots {
                if !is_image_path(&s.path) {
                    return Err(invalid(format!(
                        "screenshot `{}` must be a .png, .jpg or .webp file",
                        s.path
                    )));
                }
                s.alt.check("a screenshot's alt text")?;
            }
        }
        if self
            .icon
            .as_deref()
            .is_some_and(|i| !is_image_path(i) && !i.to_ascii_lowercase().ends_with(".svg"))
        {
            return Err(invalid("the icon must be a .png, .jpg, .webp or .svg file"));
        }

        // Exactly one runtime block, the one named by `type`.
        let r = &self.runtime;
        let present = [r.http.is_some(), r.wasm.is_some(), r.ui.is_some()];
        let wanted = match r.kind {
            RuntimeType::Http => [true, false, false],
            RuntimeType::Wasm => [false, true, false],
            RuntimeType::Ui => [false, false, true],
        };
        if present != wanted {
            return Err(invalid(
                "runtime must carry exactly the block named by its type",
            ));
        }
        if let Some(h) = &r.http {
            let ok = h.base_url.starts_with("https://")
                || (h.base_url.starts_with("{{settings.")
                    && h.base_url.ends_with("}}")
                    && h.base_url[11..h.base_url.len() - 2]
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric()));
            if !ok {
                return Err(invalid(
                    "runtime.http.baseUrl must be https or a {{settings.key}} reference",
                ));
            }
            let paths = h
                .lifecycle
                .iter()
                .flat_map(|m| m.iter())
                .map(|(k, p)| {
                    if !LIFECYCLE_CALLS.contains(&k.as_str()) {
                        Err(invalid(format!("unknown lifecycle call `{k}`")))
                    } else {
                        Ok(p.as_str())
                    }
                })
                .collect::<Result<Vec<_>, _>>()?;
            for p in paths.into_iter().chain(
                [&h.events_path, &h.health_path, &h.ui_path_prefix]
                    .into_iter()
                    .flatten()
                    .map(String::as_str),
            ) {
                if !p.starts_with('/') || p.len() > 200 || p.contains("..") {
                    return Err(invalid(
                        "paths of the http runtime must start with / and stay inside the app",
                    ));
                }
            }
        }
        if let Some(w) = &r.wasm {
            if w.abi.is_some_and(|a| a != 1) {
                return Err(invalid("runtime.wasm.abi must be 1"));
            }
            let mut seen = BTreeSet::new();
            for call in w.lifecycle.iter().flatten() {
                if !LIFECYCLE_CALLS.contains(&call.as_str()) || !seen.insert(call) {
                    return Err(invalid(format!(
                        "runtime.wasm.lifecycle: `{call}` is unknown or repeated"
                    )));
                }
            }
            if let Some(l) = &w.limits {
                if l.memory_mib.is_some_and(|m| !(1..=256).contains(&m))
                    || l.timeout_ms.is_some_and(|t| !(10..=10_000).contains(&t))
                    || l.fuel
                        .is_some_and(|f| !(1000..=10_000_000_000).contains(&f))
                {
                    return Err(invalid("runtime.wasm.limits are out of range"));
                }
            }
        }

        let scopes = self.scopes.as_deref().unwrap_or_default();
        if scopes.len() > 40 {
            return Err(invalid("at most 40 scopes"));
        }
        let mut seen = BTreeSet::new();
        for g in scopes {
            g.reason.check("a scope's reason")?;
            if !seen.insert(g.scope) {
                return Err(invalid(format!(
                    "scope {} is listed twice",
                    g.scope.as_str()
                )));
            }
        }
        let egress = self.egress.as_deref().unwrap_or_default();
        if egress.len() > 10 || egress.iter().any(|e| !https_origin(e)) {
            return Err(invalid(
                "egress takes at most 10 https hosts without a path",
            ));
        }
        // A capability is only usable with the scope that grants it.
        let has = |s: Scope| seen.contains(&s);
        if !egress.is_empty() && !has(Scope::NetworkEgress) {
            return Err(invalid("egress needs the scope network:egress"));
        }

        if let Some(c) = &self.contributes {
            let pages = [
                &c.issue_panels,
                &c.project_pages,
                &c.admin_pages,
                &c.user_pages,
            ];
            let mut any_page = false;
            for list in pages.into_iter().flatten() {
                let mut ids = BTreeSet::new();
                for p in list {
                    any_page = true;
                    if !simple_id(&p.id) || !ids.insert(&p.id) {
                        return Err(invalid(format!(
                            "page id `{}` is invalid or repeated",
                            p.id
                        )));
                    }
                    p.title.check("a page title")?;
                    if p.height.is_some_and(|h| !(80..=1200).contains(&h)) {
                        return Err(invalid("a page's height must be 80 to 1200"));
                    }
                }
                if list.len() > 10 {
                    return Err(invalid("at most 10 pages of a kind"));
                }
            }
            for a in c.issue_actions.iter().flatten() {
                if !simple_id(&a.id) {
                    return Err(invalid(format!("action id `{}` is invalid", a.id)));
                }
                a.title.check("an action title")?;
                any_page |= a.entry.is_some();
            }
            for a in c.automation_actions.iter().flatten() {
                if !simple_id(&a.id) {
                    return Err(invalid(format!(
                        "automation action id `{}` is invalid",
                        a.id
                    )));
                }
                a.title.check("an automation action title")?;
                if !has(Scope::AutomationAction) {
                    return Err(invalid(
                        "automation actions need the scope automation:action",
                    ));
                }
            }
            if any_page && !has(Scope::UiContribute) {
                return Err(invalid("pages and panels need the scope ui:contribute"));
            }
            if let Some(list) = &c.endpoints {
                if list.len() > 10 {
                    return Err(invalid("at most 10 endpoints"));
                }
                if !list.is_empty() {
                    if self.runtime.kind == RuntimeType::Ui {
                        return Err(invalid(
                            "endpoints need an app that runs its own server or a module",
                        ));
                    }
                    if !has(Scope::NetworkInbound) {
                        return Err(invalid("endpoints need the scope network:inbound"));
                    }
                }
                let mut seen = BTreeSet::new();
                for e in list {
                    let ok = !e.name.is_empty()
                        && e.name.len() <= 40
                        && e.name
                            .chars()
                            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
                    if !ok || !seen.insert(&e.name) {
                        return Err(invalid(format!(
                            "endpoint name `{}` is invalid or repeated",
                            e.name
                        )));
                    }
                    if !super::runtime::valid_call_path(&e.path) {
                        return Err(invalid(format!("endpoint path `{}` is invalid", e.path)));
                    }
                }
            }
            if let Some(ev) = &c.events {
                for e in ev {
                    if !matches!(
                        e.as_str(),
                        "issue.created"
                            | "issue.updated"
                            | "issue.stage_changed"
                            | "comment.created"
                            | "app.installed"
                            | "app.uninstalled"
                    ) {
                        return Err(invalid(format!("unknown event `{e}`")));
                    }
                }
                if !ev.is_empty() && !has(Scope::EventsReceive) {
                    return Err(invalid("receiving events needs the scope events:receive"));
                }
            }
        }

        for s in self.settings.iter().flatten() {
            let mut c = s.key.chars();
            if s.key.len() > 40
                || !c.next().is_some_and(|f| f.is_ascii_lowercase())
                || !c.all(|x| x.is_ascii_alphanumeric())
            {
                return Err(invalid(format!("setting key `{}` is invalid", s.key)));
            }
            if !matches!(
                s.kind.as_str(),
                "string" | "number" | "boolean" | "url" | "select"
            ) {
                return Err(invalid(format!("setting `{}` has an unknown type", s.key)));
            }
            s.label.check("a setting label")?;
            if s.secret.unwrap_or(false) {
                // A secret is text an administrator pastes in; a value shipped in the package is no secret.
                if s.kind != "string" {
                    return Err(invalid(format!(
                        "setting `{}` is secret, so its type must be string",
                        s.key
                    )));
                }
                if s.default.is_some() {
                    return Err(invalid(format!(
                        "setting `{}` is secret and cannot have a default",
                        s.key
                    )));
                }
            }
        }
        if self.settings.as_ref().is_some_and(|s| s.len() > 20) {
            return Err(invalid("at most 20 settings"));
        }
        if has(Scope::IdentityService) && self.runtime.kind != RuntimeType::Wasm {
            return Err(invalid(
                "the scope identity:service is for an app that runs a module",
            ));
        }
        self.check_credentials(has(Scope::NetworkEgress))?;
        if self
            .storage
            .as_ref()
            .and_then(|s| s.quota_ki_b)
            .is_some_and(|q| q > 102_400)
        {
            return Err(invalid("storage.quotaKiB is above 100 MiB"));
        }
        if self
            .storage
            .as_ref()
            .is_some_and(|s| s.quota_ki_b.unwrap_or(0) > 0)
            && !has(Scope::StorageOwn)
        {
            return Err(invalid("storage needs the scope storage:own"));
        }
        if let Some(d) = &self.data_on_uninstall {
            if !matches!(d.as_str(), "ask" | "delete" | "keep") {
                return Err(invalid("dataOnUninstall is ask, delete or keep"));
            }
        }
        for (lang, _) in self.i18n.iter().flatten() {
            if !valid_lang(lang) {
                return Err(invalid(format!("i18n: `{lang}` is not a language tag")));
            }
        }
        for p in self.referenced_paths() {
            if !valid_path(p) {
                return Err(invalid(format!(
                    "`{p}` is not a valid path inside the package"
                )));
            }
        }
        Ok(())
    }
}

fn https_origin(s: &str) -> bool {
    url::Url::parse(s).is_ok_and(|u| {
        u.scheme() == "https"
            && u.host_str().is_some()
            && u.path() == "/"
            && !s.ends_with('/')
            && u.query().is_none()
    })
}
