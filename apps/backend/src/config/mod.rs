//! Configuration is read from the environment only. No secret has a default value:
//! a missing or weak secret stops the server at startup.

mod ai;
mod service_desk;
mod sso;
pub mod storage;

use std::{env, net::SocketAddr};

use self::{
    ai::ai_from_env, service_desk::service_desk_from_env, sso::sso_from_env,
    storage::storage_from_env,
};
pub use self::{
    ai::{AiConfig, DEFAULT_MAX_OUTPUT_TOKENS, DEFAULT_MODEL_NAME},
    service_desk::{ImapConfig, ServiceDeskMailConfig},
    sso::{OAuthProvider, OidcMeta, OidcSettings, SamlConfig, SsoConfig},
    storage::StorageConfig,
};

#[derive(Clone)]
pub struct Config {
    pub database_url: String,
    pub jwt_secret: Vec<u8>,
    pub frontend_url: String,
    pub bind_addr: SocketAddr,
    pub registration_enabled: bool,
    /// Who may start workspaces until the admin panel says otherwise (`WORK_WORKSPACE_CREATION`):
    /// `admins` (the default), `granted` or `everyone`.
    pub workspace_creation: String,
    /// Use the last `X-Forwarded-For` entry as client IP. Enable only behind a proxy you control.
    /// How many proxies in front of the backend append to `X-Forwarded-For` and are trusted to;
    /// see `security::client_ip`. 0 uses the TCP peer address.
    pub trusted_proxy_hops: usize,
    pub upload_dir: String,
    pub max_upload_bytes: usize,
    pub smtp: Option<SmtpConfig>,
    /// 32-byte key (base64) used to encrypt third-party tokens at rest. Integrations stay
    /// disabled while it is unset.
    pub encryption_key: Option<[u8; 32]>,
    pub slack: Option<SlackConfig>,
    /// Allow automations to call internal addresses. Off by default (SSRF protection); for local development only.
    pub webhook_allow_private: bool,
    /// Allow plain `http://` webhook targets. Off by default.
    pub webhook_allow_http: bool,
    /// Imports may read from internal addresses (Jira/Confluence Data Center on the intranet).
    pub import_allow_private: bool,
    /// Imports may read from plain `http://` addresses.
    pub import_allow_http: bool,
    /// Extension repositories may be on internal addresses (`WORK_EXTENSIONS_ALLOW_PRIVATE`); for a repository on the intranet.
    pub extensions_allow_private: bool,
    /// Extension repositories may use plain `http://` (`WORK_EXTENSIONS_ALLOW_HTTP`); for trying things out.
    pub extensions_allow_http: bool,
    /// How often the index of each app repository is read again, in minutes
    /// (`WORK_EXTENSIONS_REFRESH_MINUTES`, 60; 0 switches the background job off). A revocation takes
    /// effect on the next read.
    pub extensions_refresh_minutes: u32,
    /// Allow automations to e-mail addresses that are not project members. Off by default (spam relay protection).
    pub allow_external_email: bool,
    /// The released version (`0.2.0`), set in the image from the release tag; `dev` otherwise.
    pub version: String,
    /// Look up the newest release on GitHub now and then, to tell administrators about updates.
    /// On unless `WORK_UPDATE_CHECK=false`. The request carries nothing about the instance.
    pub update_check: bool,
    /// How long records about people are kept (see [`Retention`]).
    pub retention: Retention,
    /// Sign-in, registration and similar attempts allowed per source address and minute.
    pub auth_rate_limit: u32,
    /// Keep rate-limit counters in Postgres so several instances share one budget.
    pub shared_rate_limit: bool,
    /// New accounts must confirm their e-mail address before they exist. Needs SMTP; on by default
    /// whenever SMTP is configured.
    pub require_email_verification: bool,
    /// Sign in with Google, GitHub, Microsoft, Slack or a SAML identity provider.
    pub sso: SsoConfig,
    pub storage: StorageConfig,
    /// Run the background scheduler (date-based automations) in this process. Safe on several
    /// instances at once; switch it off on instances that should not do background work.
    pub scheduler: bool,
    /// Passkeys are bound to this domain (default: the host of `WORK_FRONTEND_URL`). May name a
    /// parent domain so one passkey works across subdomains.
    pub webauthn_rp_id: Option<String>,
    /// The self-hosted language model from the environment. An admin can set or replace it in the
    /// app (Administration → AI); that choice wins. `None` and nothing set there: the AI features are off.
    pub ai: Option<AiConfig>,
    /// Addresses of the instance for service desks, and the mailbox they arrive in.
    pub service_desk_mail: Option<ServiceDeskMailConfig>,
    /// Mailboxes of service desks may be on internal addresses. Off by default (SSRF protection).
    pub mailbox_allow_private: bool,
    /// Where local backups are kept, and where archives are put together (`WORK_BACKUP_DIR`).
    pub backup_dir: String,
    /// Encrypts backup archives (32 bytes, base64; `WORK_BACKUP_KEY`). Without it they are plain.
    pub backup_key: Option<[u8; 32]>,
}

#[derive(Clone)]
pub struct SmtpConfig {
    pub host: String,
    pub port: u16,
    pub user: Option<String>,
    pub pass: Option<String>,
    pub from: String,
    /// `starttls` (default), `tls` or `none` (only sensible for a local test relay)
    pub tls: String,
}

#[derive(Clone)]
pub struct SlackConfig {
    pub client_id: String,
    pub client_secret: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("environment variable {0} is required")]
    Missing(&'static str),
    #[error("{0}")]
    Invalid(String),
}

fn required(name: &'static str) -> Result<String, ConfigError> {
    match env::var(name) {
        Ok(v) if !v.trim().is_empty() => Ok(v),
        _ => Err(ConfigError::Missing(name)),
    }
}

/// The version as the image states it (`0.2.0`, `v0.2.0`, `dev-1a2b3c4`); anything odd is `dev`.
pub fn version_from(value: Option<&str>) -> String {
    let v = value.map(str::trim).unwrap_or("");
    let v = v.strip_prefix('v').unwrap_or(v);
    let ok = !v.is_empty()
        && v.len() <= 64
        && v.starts_with(|c: char| c.is_ascii_alphanumeric())
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || ".+-".contains(c));
    if ok {
        v.to_owned()
    } else {
        "dev".to_owned()
    }
}

/// A 32-byte key in base64 from the environment; unset or empty is `None`.
fn key_from_env(name: &str) -> Result<Option<[u8; 32]>, ConfigError> {
    match env::var(name) {
        Ok(v) if !v.trim().is_empty() => {
            use base64::Engine;
            let raw = base64::engine::general_purpose::STANDARD
                .decode(v.trim())
                .map_err(|_| ConfigError::Invalid(format!("{name} must be base64")))?;
            let key: [u8; 32] = raw.try_into().map_err(|_| {
                ConfigError::Invalid(format!(
                    "{name} must decode to 32 bytes (openssl rand -base64 32)"
                ))
            })?;
            Ok(Some(key))
        }
        _ => Ok(None),
    }
}

/// How many days records about people are kept before the daily clean-up removes them (GDPR:
/// storage limitation). `0` keeps them for good.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Retention {
    /// Administration log (`WORK_RETAIN_AUDIT_DAYS`, 365).
    pub audit_days: u32,
    /// Notifications, read or not (`WORK_RETAIN_NOTIFICATIONS_DAYS`, 90).
    pub notifications_days: u32,
    /// Automation runs with their steps and errors (`WORK_RETAIN_AUTOMATION_RUNS_DAYS`, 30).
    pub automation_runs_days: u32,
    /// Raw data and problems of finished imports (`WORK_RETAIN_IMPORTS_DAYS`, 30).
    pub imports_days: u32,
    /// Ended sign-in sessions with their IP address and browser (`WORK_RETAIN_SESSIONS_DAYS`, 30).
    pub sessions_days: u32,
}

impl Default for Retention {
    fn default() -> Self {
        Self {
            audit_days: 365,
            notifications_days: 90,
            automation_runs_days: 30,
            imports_days: 30,
            sessions_days: 30,
        }
    }
}

impl Retention {
    fn from_env() -> Result<Self, ConfigError> {
        let d = Self::default();
        let days = |name: &str, default: u32| -> Result<u32, ConfigError> {
            match env::var(name) {
                Ok(v) if !v.trim().is_empty() => v
                    .trim()
                    .parse::<u32>()
                    .ok()
                    .filter(|n| *n <= 36_500)
                    .ok_or_else(|| {
                        ConfigError::Invalid(format!(
                            "{name} must be a number of days (0 keeps for good)"
                        ))
                    }),
                _ => Ok(default),
            }
        };
        Ok(Self {
            audit_days: days("WORK_RETAIN_AUDIT_DAYS", d.audit_days)?,
            notifications_days: days("WORK_RETAIN_NOTIFICATIONS_DAYS", d.notifications_days)?,
            automation_runs_days: days("WORK_RETAIN_AUTOMATION_RUNS_DAYS", d.automation_runs_days)?,
            imports_days: days("WORK_RETAIN_IMPORTS_DAYS", d.imports_days)?,
            sessions_days: days("WORK_RETAIN_SESSIONS_DAYS", d.sessions_days)?,
        })
    }
}

pub(super) fn flag(name: &str) -> bool {
    env::var(name).map(|v| v == "true").unwrap_or(false)
}

/// A secret made of a few repeated characters (`aaaa...`, a typed placeholder) passes a length
/// check but is guessable. Random output of `openssl rand` has many distinct bytes.
fn looks_random(secret: &[u8]) -> bool {
    let mut seen = [false; 256];
    for &b in secret {
        seen[b as usize] = true;
    }
    seen.iter().filter(|x| **x).count() >= 12
}

/// `http://` on this machine only: the host must be exactly `localhost` or a loopback address,
/// not merely start with it (`http://localhost.example.com`).
pub fn is_local_http(url: &str) -> bool {
    let Ok(u) = url::Url::parse(url) else {
        return false;
    };
    u.scheme() == "http"
        && match u.host() {
            Some(url::Host::Domain(d)) => d == "localhost",
            Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
            None => false,
        }
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        let jwt_secret = required("WORK_JWT_SECRET")?.into_bytes();
        if jwt_secret.len() < 32 || !looks_random(&jwt_secret) {
            return Err(ConfigError::Invalid(
                "WORK_JWT_SECRET must be at least 32 random bytes (e.g. `openssl rand -base64 48`)"
                    .into(),
            ));
        }
        let frontend_url = required("WORK_FRONTEND_URL")?
            .trim_end_matches('/')
            .to_owned();
        if !(frontend_url.starts_with("https://") || is_local_http(&frontend_url)) {
            return Err(ConfigError::Invalid(
                "WORK_FRONTEND_URL must be https:// (http:// is only accepted for localhost)"
                    .into(),
            ));
        }
        let bind_addr = env::var("WORK_BIND_ADDR")
            .unwrap_or_else(|_| "127.0.0.1:3001".into())
            .parse()
            .map_err(|e| ConfigError::Invalid(format!("WORK_BIND_ADDR: {e}")))?;
        let registration_enabled = env::var("WORK_REGISTRATION_ENABLED")
            .map(|v| v != "false")
            .unwrap_or(true);
        let workspace_creation = match env::var("WORK_WORKSPACE_CREATION").as_deref() {
            Err(_) => "admins".to_owned(),
            Ok(v @ ("admins" | "granted" | "everyone")) => v.to_owned(),
            Ok(v) => {
                return Err(ConfigError::Invalid(format!(
                    "WORK_WORKSPACE_CREATION must be `admins`, `granted` or `everyone`, not `{v}`"
                )))
            }
        };

        // WORK_TRUST_FORWARDED_FOR=true is the older spelling of one trusted proxy.
        let trusted_proxy_hops = match env::var("WORK_TRUSTED_PROXY_HOPS") {
            Ok(v) => v.parse().map_err(|_| {
                ConfigError::Invalid("WORK_TRUSTED_PROXY_HOPS must be a number".into())
            })?,
            Err(_) => usize::from(flag("WORK_TRUST_FORWARDED_FOR")),
        };

        let upload_dir = env::var("WORK_UPLOAD_DIR").unwrap_or_else(|_| "uploads".into());
        let max_upload_bytes = env::var("WORK_MAX_UPLOAD_BYTES")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(5 * 1024 * 1024);
        let smtp = match env::var("WORK_SMTP_HOST") {
            Ok(host) if !host.trim().is_empty() => {
                let tls = env::var("WORK_SMTP_TLS").unwrap_or_else(|_| "starttls".into());
                if !matches!(tls.as_str(), "starttls" | "tls" | "none") {
                    return Err(ConfigError::Invalid(
                        "WORK_SMTP_TLS must be starttls, tls or none".into(),
                    ));
                }
                Some(SmtpConfig {
                    host,
                    port: env::var("WORK_SMTP_PORT")
                        .ok()
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(587),
                    user: env::var("WORK_SMTP_USER").ok().filter(|v| !v.is_empty()),
                    pass: env::var("WORK_SMTP_PASS").ok().filter(|v| !v.is_empty()),
                    from: required("WORK_SMTP_FROM")?,
                    tls,
                })
            }
            _ => None,
        };
        let encryption_key = match env::var("WORK_ENCRYPTION_KEY") {
            Ok(v) if !v.trim().is_empty() => {
                use base64::Engine;
                let raw = base64::engine::general_purpose::STANDARD
                    .decode(v.trim())
                    .map_err(|_| {
                        ConfigError::Invalid("WORK_ENCRYPTION_KEY must be base64".into())
                    })?;
                let key: [u8; 32] = raw.try_into().map_err(|_| {
                    ConfigError::Invalid(
                        "WORK_ENCRYPTION_KEY must decode to 32 bytes (openssl rand -base64 32)"
                            .into(),
                    )
                })?;
                Some(key)
            }
            _ => None,
        };
        let slack = match (
            env::var("WORK_SLACK_CLIENT_ID"),
            env::var("WORK_SLACK_CLIENT_SECRET"),
        ) {
            (Ok(id), Ok(secret)) if !id.is_empty() && !secret.is_empty() => {
                if encryption_key.is_none() {
                    return Err(ConfigError::Invalid(
                        "Slack needs WORK_ENCRYPTION_KEY to store tokens safely".into(),
                    ));
                }
                Some(SlackConfig {
                    client_id: id,
                    client_secret: secret,
                })
            }
            _ => None,
        };

        let shared_rate_limit = match env::var("WORK_RATE_LIMIT_BACKEND").as_deref() {
            Ok("postgres") => true,
            Ok("memory") | Err(_) => false,
            Ok(other) => {
                return Err(ConfigError::Invalid(format!(
                    "WORK_RATE_LIMIT_BACKEND must be memory or postgres, got {other}"
                )))
            }
        };
        let require_email_verification =
            match env::var("WORK_REQUIRE_EMAIL_VERIFICATION").as_deref() {
                Ok("true") => true,
                Ok("false") => false,
                Err(_) | Ok("") => smtp.is_some(),
                Ok(other) => {
                    return Err(ConfigError::Invalid(format!(
                        "WORK_REQUIRE_EMAIL_VERIFICATION must be true or false, got {other}"
                    )))
                }
            };
        if require_email_verification && smtp.is_none() {
            return Err(ConfigError::Invalid(
                "WORK_REQUIRE_EMAIL_VERIFICATION=true needs WORK_SMTP_HOST (nothing could send the link)".into(),
            ));
        }

        let sso = sso_from_env(&frontend_url)?;

        Ok(Self {
            database_url: required("WORK_DATABASE_URL")?,
            jwt_secret,
            frontend_url,
            bind_addr,
            registration_enabled,
            workspace_creation,
            trusted_proxy_hops,
            upload_dir,
            max_upload_bytes,
            smtp,
            encryption_key,
            slack,
            webhook_allow_private: flag("WORK_WEBHOOK_ALLOW_PRIVATE"),
            webhook_allow_http: flag("WORK_WEBHOOK_ALLOW_HTTP"),
            import_allow_private: flag("WORK_IMPORT_ALLOW_PRIVATE"),
            import_allow_http: flag("WORK_IMPORT_ALLOW_HTTP"),
            extensions_allow_private: flag("WORK_EXTENSIONS_ALLOW_PRIVATE"),
            extensions_allow_http: flag("WORK_EXTENSIONS_ALLOW_HTTP"),
            extensions_refresh_minutes: match env::var("WORK_EXTENSIONS_REFRESH_MINUTES") {
                Err(_) => 60,
                Ok(v) => match v.trim().parse::<u32>() {
                    Ok(m) if m == 0 || (5..=10_080).contains(&m) => m,
                    _ => {
                        return Err(ConfigError::Invalid(
                            "WORK_EXTENSIONS_REFRESH_MINUTES must be 0 (off) or 5 to 10080".into(),
                        ))
                    }
                },
            },
            allow_external_email: flag("WORK_ALLOW_EXTERNAL_EMAIL"),
            version: version_from(env::var("WORK_VERSION").ok().as_deref()),
            update_check: !matches!(
                env::var("WORK_UPDATE_CHECK").ok().as_deref().map(str::trim),
                Some("false" | "0" | "off" | "no")
            ),
            retention: Retention::from_env()?,
            auth_rate_limit: env::var("WORK_AUTH_RATE_LIMIT")
                .ok()
                .and_then(|v| v.parse().ok())
                .filter(|n| *n >= 1)
                .unwrap_or(10),
            shared_rate_limit,
            require_email_verification,
            sso,
            storage: storage_from_env()?,
            scheduler: env::var("WORK_SCHEDULER")
                .map(|v| v != "false")
                .unwrap_or(true),
            webauthn_rp_id: env::var("WORK_WEBAUTHN_RP_ID")
                .ok()
                .map(|v| v.trim().to_lowercase())
                .filter(|v| !v.is_empty()),
            ai: ai_from_env()?,
            service_desk_mail: service_desk_from_env()?,
            mailbox_allow_private: flag("WORK_SERVICEDESK_ALLOW_PRIVATE"),
            backup_dir: env::var("WORK_BACKUP_DIR")
                .ok()
                .filter(|d| !d.trim().is_empty())
                .unwrap_or_else(|| "backups".into()),
            backup_key: key_from_env("WORK_BACKUP_KEY")?,
        })
    }
}

#[cfg(test)]
impl Config {
    /// A complete configuration for tests: nothing optional is switched on, limits are generous
    /// and webhooks may reach local receivers. Tests change what they need.
    pub fn for_tests() -> Self {
        Self {
            database_url: String::new(),
            jwt_secret: b"test-only-secret-test-only-secret-0123".to_vec(),
            frontend_url: "https://example.test".into(),
            bind_addr: "127.0.0.1:0".parse().expect("valid address"),
            registration_enabled: true,
            // Most tests set up their own workspaces; `workspaces_are_made_by_admins` checks the default.
            workspace_creation: "everyone".into(),
            trusted_proxy_hops: 1,
            upload_dir: std::env::temp_dir()
                .join("work-test-uploads")
                .to_string_lossy()
                .into_owned(),
            max_upload_bytes: 1024 * 1024,
            smtp: None,
            encryption_key: None,
            slack: None,
            webhook_allow_private: true,
            webhook_allow_http: true,
            import_allow_private: true,
            import_allow_http: true,
            extensions_allow_private: true,
            extensions_allow_http: true,
            extensions_refresh_minutes: 60,
            allow_external_email: false,
            version: "dev".into(),
            update_check: false,
            retention: Retention::default(),
            auth_rate_limit: 1000,
            shared_rate_limit: false,
            require_email_verification: false,
            sso: Default::default(),
            storage: Default::default(),
            scheduler: false,
            webauthn_rp_id: None,
            ai: None,
            service_desk_mail: None,
            mailbox_allow_private: true,
            backup_dir: std::env::temp_dir()
                .join(format!("work-test-backups-{}", uuid::Uuid::new_v4()))
                .to_string_lossy()
                .into_owned(),
            backup_key: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_http_only_on_this_machine() {
        for ok in [
            "http://localhost",
            "http://localhost:3000",
            "http://127.0.0.1:3000",
            "http://[::1]:3000",
        ] {
            assert!(is_local_http(ok), "{ok}");
        }
        for bad in [
            "http://localhost.evil.test",
            "http://localhostx",
            "http://example.com",
            "https://localhost",
            "localhost",
        ] {
            assert!(!is_local_http(bad), "{bad}");
        }
    }

    #[test]
    fn a_repeated_character_is_no_secret() {
        assert!(!looks_random(&[b'a'; 48]));
        assert!(!looks_random(b"abababababababababababababababab"));
        assert!(looks_random(b"test-only-secret-test-only-secret-0123"));
        assert!(looks_random(b"q3Z9kL0pXw8vR2mN5tB7yC1uH4jF6dS0aE+gK/Vt"));
    }
}
