//! Reading from Jira and Confluence, Cloud and Data Center.
//!
//! * The address is checked like a webhook target (`security::ssrf`): public hosts only, unless
//!   the instance allows internal ones for imports (`WORK_IMPORT_ALLOW_PRIVATE`), and the
//!   connection is pinned to the checked address. Redirects are not followed.
//! * Cloud signs in with an e-mail address and an API token (Basic), Data Center with a personal
//!   access token (Bearer). Credentials never appear in URLs, logs or errors.
//! * Requests are spaced out (requests per second) and retried: `429`/`503` after `Retry-After`,
//!   other server errors and network failures with growing pauses.

use std::time::{Duration, Instant};

use base64::{engine::general_purpose::STANDARD, Engine};
use reqwest::{StatusCode, Url};
use serde_json::{json, Value};
use tokio::sync::Mutex;

use crate::security::ssrf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Product {
    Jira,
    Confluence,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flavor {
    Cloud,
    DataCenter,
}

impl Flavor {
    pub fn as_str(self) -> &'static str {
        match self {
            Flavor::Cloud => "cloud",
            Flavor::DataCenter => "datacenter",
        }
    }
}

pub enum Auth {
    /// Cloud: account e-mail and API token.
    Basic { email: String, token: String },
    /// Data Center: personal access token.
    Bearer(String),
}

impl Auth {
    fn header(&self) -> String {
        match self {
            Auth::Basic { email, token } => {
                format!("Basic {}", STANDARD.encode(format!("{email}:{token}")))
            }
            Auth::Bearer(t) => format!("Bearer {t}"),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("the address is not valid: {0}")]
    Url(String),
    #[error("the address is not allowed: {0}")]
    Blocked(String),
    #[error("the server could not be reached: {0}")]
    Network(String),
    #[error("sign-in failed: check the e-mail address and token")]
    Auth,
    #[error("the account may not read this")]
    Forbidden,
    #[error("not found")]
    NotFound,
    #[error("the server answered HTTP {0}")]
    Status(u16),
    #[error("the server answered something unexpected: {0}")]
    Unexpected(String),
}

/// The site as the person typed it, cleaned: scheme, lower-case host, port, path without a
/// trailing slash (a Data Center context path stays). Cloud sites lose a typed `/wiki`.
/// Returns the identity of the source instance and whether it is Atlassian Cloud.
pub fn normalise_site(input: &str) -> Result<(String, Flavor), ImportError> {
    let url = Url::parse(input.trim()).map_err(|e| ImportError::Url(e.to_string()))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(ImportError::Url("use an http(s) address".into()));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(ImportError::Url("no credentials in the address".into()));
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(ImportError::Url("no query or fragment".into()));
    }
    let host = url
        .host_str()
        .ok_or_else(|| ImportError::Url("no host".into()))?
        .to_lowercase();
    let cloud = host.ends_with(".atlassian.net");
    let mut path = url.path().trim_end_matches('/').to_owned();
    if cloud {
        path = path.trim_end_matches("/wiki").to_owned();
        if !path.is_empty() {
            return Err(ImportError::Url(
                "an Atlassian Cloud site is just https://<site>.atlassian.net".into(),
            ));
        }
    }
    let port = url.port().map(|p| format!(":{p}")).unwrap_or_default();
    Ok((
        format!("{}://{host}{port}{path}", url.scheme()),
        if cloud {
            Flavor::Cloud
        } else {
            Flavor::DataCenter
        },
    ))
}

/// Seconds to wait from a `Retry-After` header (seconds or an HTTP date), at most two minutes.
pub fn retry_after(value: Option<&str>, now: std::time::SystemTime) -> Duration {
    let max = Duration::from_secs(120);
    let Some(v) = value.map(str::trim) else {
        return Duration::from_secs(5);
    };
    if let Ok(secs) = v.parse::<u64>() {
        return Duration::from_secs(secs).min(max);
    }
    match httpdate_parse(v) {
        Some(at) => at.duration_since(now).unwrap_or_default().min(max),
        None => Duration::from_secs(5),
    }
}

fn httpdate_parse(v: &str) -> Option<std::time::SystemTime> {
    let t = chrono::DateTime::parse_from_rfc2822(v).ok()?;
    let secs = u64::try_from(t.timestamp()).ok()?;
    Some(std::time::UNIX_EPOCH + Duration::from_secs(secs))
}

/// Spaces requests out to at most `per_second`.
struct Pacer {
    next: Mutex<Instant>,
    gap: Duration,
}

impl Pacer {
    async fn wait(&self) {
        let mut next = self.next.lock().await;
        let now = Instant::now();
        if *next > now {
            tokio::time::sleep(*next - now).await;
        }
        *next = Instant::now().max(*next) + self.gap;
    }
}

pub struct Client {
    pub product: Product,
    pub flavor: Flavor,
    /// Where the REST APIs live: the site, plus `/wiki` for Confluence Cloud.
    api: String,
    auth: String,
    http: reqwest::Client,
    pacer: Pacer,
}

pub struct Connect<'a> {
    pub product: Product,
    pub site: &'a str,
    pub auth: Auth,
    pub allow_private: bool,
    pub allow_http: bool,
    pub requests_per_second: u32,
}

impl Client {
    pub async fn connect(c: Connect<'_>) -> Result<Client, ImportError> {
        let (site, flavor) = normalise_site(c.site)?;
        let url = ssrf::validate_url(&site, c.allow_http)
            .map_err(|e| ImportError::Blocked(e.to_string()))?;
        let addr = ssrf::resolve_checked(&url, c.allow_private)
            .await
            .map_err(|e| ImportError::Blocked(e.to_string()))?;
        let mut builder = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(120))
            .connect_timeout(Duration::from_secs(15))
            .user_agent("work-import/1");
        if let Some(url::Host::Domain(host)) = url.host() {
            builder = builder.resolve(host, addr); // the address that was checked
        }
        let http = builder
            .build()
            .map_err(|e| ImportError::Network(e.without_url().to_string()))?;
        let api = match (c.product, flavor) {
            (Product::Confluence, Flavor::Cloud) => format!("{site}/wiki"),
            _ => site,
        };
        Ok(Client {
            product: c.product,
            flavor,
            api,
            auth: c.auth.header(),
            http,
            pacer: Pacer {
                next: Mutex::new(Instant::now()),
                gap: Duration::from_millis(1000 / u64::from(c.requests_per_second.clamp(1, 100))),
            },
        })
    }

    /// `GET` a path below the API base (`/rest/api/3/myself`) and parse the JSON answer.
    pub async fn get(&self, path: &str) -> Result<Value, ImportError> {
        self.send(reqwest::Method::GET, path, None).await
    }

    pub async fn post(&self, path: &str, body: Value) -> Result<Value, ImportError> {
        self.send(reqwest::Method::POST, path, Some(body)).await
    }

    async fn send(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value, ImportError> {
        debug_assert!(path.starts_with('/'));
        let url = format!("{}{path}", self.api);
        let mut attempt = 0u32;
        loop {
            attempt += 1;
            self.pacer.wait().await;
            let mut req = self
                .http
                .request(method.clone(), &url)
                .header("authorization", &self.auth)
                .header("accept", "application/json");
            if let Some(b) = &body {
                req = req.json(b);
            }
            let resp = match req.send().await {
                Ok(r) => r,
                Err(e) if attempt < 5 => {
                    tracing::debug!(error = %e.without_url(), "import request failed, retrying");
                    tokio::time::sleep(backoff(attempt)).await;
                    continue;
                }
                Err(e) => return Err(ImportError::Network(e.without_url().to_string())),
            };
            let status = resp.status();
            match status {
                s if s.is_success() => {
                    return resp
                        .json::<Value>()
                        .await
                        .map_err(|e| ImportError::Unexpected(e.without_url().to_string()));
                }
                StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE if attempt < 6 => {
                    let wait = retry_after(
                        resp.headers()
                            .get("retry-after")
                            .and_then(|v| v.to_str().ok()),
                        std::time::SystemTime::now(),
                    );
                    tokio::time::sleep(wait).await;
                }
                s if s.is_server_error() && attempt < 5 => {
                    tokio::time::sleep(backoff(attempt)).await;
                }
                StatusCode::UNAUTHORIZED => return Err(ImportError::Auth),
                StatusCode::FORBIDDEN => return Err(ImportError::Forbidden),
                StatusCode::NOT_FOUND => return Err(ImportError::NotFound),
                s => return Err(ImportError::Status(s.as_u16())),
            }
        }
    }
}

fn backoff(attempt: u32) -> Duration {
    Duration::from_secs(1u64 << attempt.min(5))
}

// ---- what the import needs to know before it starts ------------------------------------------

#[derive(Debug, Clone, serde::Serialize, utoipa::ToSchema)]
pub struct Account {
    pub name: String,
    pub email: Option<String>,
}

/// Who the credentials belong to: proves that they work.
pub async fn myself(c: &Client) -> Result<Account, ImportError> {
    let v = match (c.product, c.flavor) {
        (Product::Jira, Flavor::Cloud) => c.get("/rest/api/3/myself").await?,
        (Product::Jira, Flavor::DataCenter) => c.get("/rest/api/2/myself").await?,
        (Product::Confluence, _) => c.get("/rest/api/user/current").await?,
    };
    let name = v["displayName"]
        .as_str()
        .or_else(|| v["publicName"].as_str())
        .ok_or_else(|| ImportError::Unexpected("no account in the answer".into()))?;
    Ok(Account {
        name: name.to_owned(),
        email: v["emailAddress"]
            .as_str()
            .or_else(|| v["email"].as_str())
            .map(str::to_owned),
    })
}

/// A Jira project or a Confluence space that can be imported.
#[derive(Debug, Clone, serde::Serialize, utoipa::ToSchema)]
pub struct Container {
    pub id: String,
    pub key: String,
    pub name: String,
    /// Issues or pages in it; `null` when the server did not say.
    pub count: Option<u64>,
}

const MAX_CONTAINERS: usize = 5_000;

/// The Jira projects or Confluence spaces the account can read.
pub async fn containers(c: &Client) -> Result<Vec<Container>, ImportError> {
    let mut out = vec![];
    match (c.product, c.flavor) {
        (Product::Jira, Flavor::Cloud) => {
            let mut start = 0;
            loop {
                let v = c
                    .get(&format!(
                        "/rest/api/3/project/search?startAt={start}&maxResults=50"
                    ))
                    .await?;
                let values = v["values"].as_array().cloned().unwrap_or_default();
                out.extend(values.iter().filter_map(jira_project));
                start += values.len();
                if values.is_empty()
                    || v["isLast"].as_bool().unwrap_or(true)
                    || out.len() >= MAX_CONTAINERS
                {
                    break;
                }
            }
        }
        (Product::Jira, Flavor::DataCenter) => {
            let v = c.get("/rest/api/2/project").await?;
            out.extend(v.as_array().into_iter().flatten().filter_map(jira_project));
        }
        (Product::Confluence, Flavor::Cloud) => {
            let mut next = Some("/api/v2/spaces?limit=250".to_owned());
            while let Some(path) = next.take() {
                let v = c.get(&path).await?;
                out.extend(
                    v["results"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(confluence_space),
                );
                // `_links.next` is a path below the site's `/wiki`.
                next = v["_links"]["next"]
                    .as_str()
                    .map(|n| n.trim_start_matches("/wiki").to_owned())
                    .filter(|n| n.starts_with("/api/v2/spaces?"));
                if out.len() >= MAX_CONTAINERS {
                    break;
                }
            }
        }
        (Product::Confluence, Flavor::DataCenter) => {
            let mut start = 0;
            loop {
                let v = c
                    .get(&format!("/rest/api/space?limit=100&start={start}"))
                    .await?;
                let results = v["results"].as_array().cloned().unwrap_or_default();
                out.extend(results.iter().filter_map(confluence_space));
                start += results.len();
                if results.is_empty()
                    || v["_links"]["next"].is_null()
                    || out.len() >= MAX_CONTAINERS
                {
                    break;
                }
            }
        }
    }
    out.truncate(MAX_CONTAINERS);
    Ok(out)
}

fn jira_project(v: &Value) -> Option<Container> {
    Some(Container {
        id: v["id"].as_str()?.to_owned(),
        key: v["key"].as_str()?.to_owned(),
        name: v["name"].as_str()?.to_owned(),
        count: None,
    })
}

fn confluence_space(v: &Value) -> Option<Container> {
    Some(Container {
        id: v["id"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| v["id"].as_u64().map(|n| n.to_string()))?,
        key: v["key"].as_str()?.to_owned(),
        name: v["name"].as_str()?.to_owned(),
        count: None,
    })
}

/// A key as it may appear inside a JQL or CQL string literal.
fn quoted(key: &str) -> String {
    format!("\"{}\"", key.replace('\\', "\\\\").replace('"', "\\\""))
}

/// How many issues a Jira project has, or pages a Confluence space has.
pub async fn count(c: &Client, key: &str) -> Result<u64, ImportError> {
    let v = match (c.product, c.flavor) {
        (Product::Jira, Flavor::Cloud) => {
            let v = c
                .post(
                    "/rest/api/3/search/approximate-count",
                    json!({"jql": format!("project = {}", quoted(key))}),
                )
                .await?;
            v["count"].as_u64()
        }
        (Product::Jira, Flavor::DataCenter) => {
            let jql = urlencode(&format!("project = {}", quoted(key)));
            c.get(&format!("/rest/api/2/search?jql={jql}&maxResults=0"))
                .await?["total"]
                .as_u64()
        }
        (Product::Confluence, _) => {
            let cql = urlencode(&format!("space = {} and type = page", quoted(key)));
            c.get(&format!("/rest/api/search?cql={cql}&limit=0"))
                .await?["totalSize"]
                .as_u64()
        }
    };
    v.ok_or_else(|| ImportError::Unexpected("no count in the answer".into()))
}

fn urlencode(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sites_are_normalised_and_cloud_is_recognised() {
        let ok = [
            (
                "https://Acme.atlassian.net/",
                "https://acme.atlassian.net",
                Flavor::Cloud,
            ),
            (
                "https://acme.atlassian.net/wiki",
                "https://acme.atlassian.net",
                Flavor::Cloud,
            ),
            (
                "https://jira.corp.example/",
                "https://jira.corp.example",
                Flavor::DataCenter,
            ),
            (
                "https://intra.example:8443/confluence/",
                "https://intra.example:8443/confluence",
                Flavor::DataCenter,
            ),
            (
                "http://10.0.0.5:8080",
                "http://10.0.0.5:8080",
                Flavor::DataCenter,
            ),
        ];
        for (input, site, flavor) in ok {
            assert_eq!(
                normalise_site(input).unwrap(),
                (site.to_owned(), flavor),
                "{input}"
            );
        }
        for bad in [
            "ftp://x.example",
            "https://user:pw@x.example",
            "https://x.example/?a=1",
            "https://acme.atlassian.net/jira",
            "not a url",
        ] {
            assert!(normalise_site(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn retry_after_is_bounded() {
        let now = std::time::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        assert_eq!(retry_after(Some("7"), now), Duration::from_secs(7));
        assert_eq!(retry_after(Some("100000"), now), Duration::from_secs(120));
        assert_eq!(retry_after(None, now), Duration::from_secs(5));
        assert_eq!(retry_after(Some("soon"), now), Duration::from_secs(5));
        let later = chrono::DateTime::from_timestamp(1_800_000_030, 0)
            .unwrap()
            .to_rfc2822();
        assert_eq!(retry_after(Some(&later), now), Duration::from_secs(30));
    }

    #[test]
    fn keys_are_quoted_for_queries() {
        assert_eq!(quoted("ENG"), "\"ENG\"");
        assert_eq!(quoted("a\"b\\c"), "\"a\\\"b\\\\c\"");
    }

    #[test]
    fn credentials_go_into_the_header_only() {
        let email = "a@example.test".to_owned();
        let token = String::from_utf8(vec![b'x'; 12]).unwrap();
        let h = Auth::Basic {
            email,
            token: token.clone(),
        }
        .header();
        assert!(h.starts_with("Basic ") && !h.contains(&token));
        assert_eq!(
            Auth::Bearer(token.clone()).header(),
            format!("Bearer {token}")
        );
    }
}
