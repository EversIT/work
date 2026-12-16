//! What a module may fetch from the network (`network:egress`): the hosts the administrator agreed to
//! when the app was installed, and nothing else.
//!
//! The gates, in the order they are tried (each answers with a status; none of them traps the module):
//! the scope is granted, the address is a plain https address, its origin is on the list the
//! administrator approved (`granted_egress`, never the manifest), the app is within its rate limit.
//! Then the request goes out through `outbound`, which checks the address again for what it points at
//! (no private ranges), connects to the checked address and never follows a redirect.
//!
//! work sends only what the module put in the request. No `X-Work-*` header, no installation secret, no
//! session of the person, no forwarded address.

use std::{collections::BTreeMap, time::Duration};

use base64::{engine::general_purpose::STANDARD as B64, Engine};
use reqwest::{Method, Url};
use serde_json::{json, Value};
use uuid::Uuid;

use super::{
    credentials,
    outbound::{self, Outgoing, SendError},
};
use crate::{security::ssrf, state::AppState};

/// What a request may carry and what an answer may be.
pub const MAX_BODY: usize = 1024 * 1024;
const MAX_HEADERS: usize = 20;
const MAX_HEADER_BYTES: usize = 8 * 1024;
const LONGEST: Duration = Duration::from_secs(10);
/// The headers of an answer a module gets to see.
const SHOWN: &[&str] = &[
    "content-type",
    "location",
    "retry-after",
    "etag",
    "last-modified",
];

/// Who is asking: the installation as it was consented to.
pub struct Asker {
    pub installation: Uuid,
    /// Nobody for an event or a call from outside.
    pub person: Option<Uuid>,
    pub trigger: &'static str,
    pub ext_id: String,
    pub version: String,
    pub granted: Vec<String>,
    /// The origins the administrator approved (`https://host[:port]`).
    pub egress: Vec<String>,
    /// The secret settings of the installation. A module never sees them: work puts one into a header
    /// where the module wrote `{{secret.<key>}}`, when the request goes out.
    pub secrets: BTreeMap<String, String>,
    /// Secrets whose time has run out.
    pub expired: std::collections::BTreeSet<String>,
    /// The keys of the credentials the app declares: named like a secret, but work holds a token for them
    /// that it renews (`credentials`).
    pub credentials: std::collections::BTreeSet<String>,
}

pub struct Req {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// Is `url` on one of the approved origins? Scheme, host and port must be the same; nothing is matched
/// loosely (a subdomain, another port or a trailing dot is another origin). Both sides are parsed, so
/// spellings the URL parser treats as the same host (upper case, odd IPv4 forms) are the same.
/// `allow_http` is the instance's own switch for trying things out: it lets `http` match an approved
/// `https` origin of the same host and port.
pub fn origin_allowed(url: &Url, approved: &[String], allow_http: bool) -> bool {
    approved.iter().filter_map(|o| Url::parse(o).ok()).any(|a| {
        a.host().is_some()
            && a.host() == url.host()
            && a.port_or_known_default() == url.port_or_known_default()
            && (a.scheme() == url.scheme() || (allow_http && url.scheme() == "http"))
    })
}

/// Headers a module may not set: the ones that are about the connection, that name the target or the
/// body, that carry the browser's session, or that speak for work.
fn forbidden(name: &str) -> bool {
    matches!(
        name,
        "host"
            | "content-length"
            | "transfer-encoding"
            | "connection"
            | "upgrade"
            | "te"
            | "trailer"
            | "keep-alive"
            | "expect"
            | "cookie"
            | "set-cookie"
            | "forwarded"
            | "via"
            | "user-agent"
    ) || name.starts_with("proxy-")
        || name.starts_with("sec-")
        || name.starts_with("x-forwarded-")
        || name.starts_with("x-work-")
}

fn header_name_ok(n: &str) -> bool {
    !n.is_empty()
        && n.len() <= 100
        && n.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The request a module made, as far as it is well formed. The error is for the module's eyes.
pub fn parse(v: &Value) -> Result<Req, &'static str> {
    let method = v.get("method").and_then(Value::as_str).unwrap_or("GET");
    let method = match method.to_ascii_uppercase().as_str() {
        "GET" => Method::GET,
        "POST" => Method::POST,
        "PUT" => Method::PUT,
        "PATCH" => Method::PATCH,
        "DELETE" => Method::DELETE,
        _ => return Err("the method is not allowed"),
    };
    let url = v
        .get("url")
        .and_then(Value::as_str)
        .ok_or("a url is needed")?
        .to_owned();
    let mut headers = Vec::new();
    let mut total = 0;
    if let Some(h) = v.get("headers") {
        let h = h.as_object().ok_or("headers must be an object")?;
        if h.len() > MAX_HEADERS {
            return Err("too many headers");
        }
        for (k, val) in h {
            let k = k.to_ascii_lowercase();
            let val = val.as_str().ok_or("a header value must be text")?;
            if !header_name_ok(&k) || forbidden(&k) {
                return Err("a header is not allowed");
            }
            if val.bytes().any(|b| b.is_ascii_control() && b != b'\t') || !val.is_ascii() {
                return Err("a header value is not allowed");
            }
            total += k.len() + val.len();
            if total > MAX_HEADER_BYTES {
                return Err("the headers are too large");
            }
            headers.push((k, val.to_owned()));
        }
    }
    let body = match v.get("body").filter(|b| !b.is_null()) {
        None => Vec::new(),
        Some(b) => {
            let text = b.as_str().ok_or("the body must be text")?;
            let raw = match v.get("bodyEncoding").and_then(Value::as_str) {
                None | Some("utf8") => text.as_bytes().to_vec(),
                Some("base64") => B64.decode(text).map_err(|_| "the body is not base64")?,
                Some(_) => return Err("bodyEncoding is utf8 or base64"),
            };
            if raw.len() > MAX_BODY {
                return Err("the body is larger than 1 MiB");
            }
            raw
        }
    };
    // A secret can be used in a header and nowhere else: not in the address (it would end up in logs
    // of the host and of everything in between) and not in a body.
    let placeholder = PLACEHOLDER.as_bytes();
    if url.contains(PLACEHOLDER) || body.windows(placeholder.len()).any(|w| w == placeholder) {
        return Err("secrets can only be used in header values");
    }
    if !body.is_empty() && !matches!(method, Method::POST | Method::PUT | Method::PATCH) {
        return Err("only POST, PUT and PATCH carry a body");
    }
    Ok(Req {
        method,
        url,
        headers,
        body,
    })
}

/// The names in the placeholders of `value` (those that are closed; `substitute` refuses the rest).
fn placeholder_keys(value: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = value;
    while let Some(i) = rest.find(PLACEHOLDER) {
        let inner = &rest[i + PLACEHOLDER.len()..];
        let Some(end) = inner.find("}}") else { break };
        out.push(&inner[..end]);
        rest = &inner[end + 2..];
    }
    out
}

/// What a module is told when a secret's time has run out.
pub const EXPIRED: &str = "this secret has expired";

const PLACEHOLDER: &str = "{{secret.";

/// `value` with every `{{secret.<key>}}` replaced by that secret. A key that is not a set secret is an
/// error, and so is a placeholder that is not closed: nothing is sent with half a secret in it. The error
/// never contains a value.
pub fn substitute(
    value: &str,
    secrets: &BTreeMap<String, String>,
    expired: &std::collections::BTreeSet<String>,
) -> Result<String, &'static str> {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(i) = rest.find(PLACEHOLDER) {
        out.push_str(&rest[..i]);
        let inner = &rest[i + PLACEHOLDER.len()..];
        let end = inner.find("}}").ok_or("a placeholder is not closed")?;
        if expired.contains(&inner[..end]) {
            return Err(EXPIRED);
        }
        let secret = secrets.get(&inner[..end]).ok_or("no such secret")?;
        out.push_str(secret);
        rest = &inner[end + 2..];
    }
    out.push_str(rest);
    if out.len() > MAX_HEADER_BYTES {
        return Err("the headers are too large");
    }
    Ok(out)
}

fn answer(status: u16, body: Value) -> (u16, Value) {
    (status, body)
}

/// Does what the module asked, if it may. `left` is what remains of the module's time. The result is the
/// status and body the module is told.
pub async fn fetch(s: &AppState, who: &Asker, req: Req, left: Duration) -> (u16, Value) {
    if !who.granted.iter().any(|g| g == "network:egress") {
        return answer(403, Value::Null);
    }
    let url = match ssrf::validate_url(&req.url, s.config.extensions_allow_http) {
        Ok(u) => u,
        Err(_) => return answer(400, json!({"error": "the url is not allowed"})),
    };
    if !origin_allowed(&url, &who.egress, s.config.extensions_allow_http) {
        return answer(
            403,
            json!({"error": "this host is not on the approved list"}),
        );
    }
    // Many people's calls must not turn work into an amplifier against an approved host.
    if !s
        .app_egress_limiter
        .check(&format!("egress:{}", who.installation))
        .await
    {
        return answer(429, json!({"error": "too many requests for this app"}));
    }
    // Only now, for a host that is approved, do secrets go into the headers. A credential is asked for
    // here, and so only for a request that is about to go out; its token is renewed first if it must be.
    let mut req = req;
    let mut secrets = who.secrets.clone();
    for (_, v) in &req.headers {
        for k in placeholder_keys(v) {
            if who.credentials.contains(k) && !secrets.contains_key(k) {
                match credentials::token(s, who.installation, k).await {
                    Ok(t) => {
                        secrets.insert(k.to_owned(), t);
                    }
                    Err(m) => return answer(400, json!({"error": m})),
                }
            }
        }
    }
    for (_, v) in req.headers.iter_mut() {
        match substitute(v, &secrets, &who.expired) {
            Ok(done) => *v = done,
            Err(m) => return answer(400, json!({"error": m})),
        }
    }
    // Changes are written down, with the host but not the path or query (they may carry secrets).
    if !matches!(req.method, Method::GET) {
        // With nobody behind the call the entry has no actor and says what started it.
        let _ = sqlx::query(
            "INSERT INTO admin_audit (actor, action, target, detail) VALUES ($1, 'extension.egress', $2, $3)",
        )
        .bind(who.person)
        .bind(&who.ext_id)
        .bind(json!({"app": who.ext_id, "version": who.version, "method": req.method.as_str(), "host": url.host_str(), "trigger": who.trigger}))
        .execute(&s.db)
        .await;
    }
    let sent = outbound::send(Outgoing {
        method: req.method,
        url: url.as_str(),
        headers: req.headers,
        body: req.body,
        allow_http: s.config.extensions_allow_http,
        // The instance's own switch, never a choice of the app.
        allow_private: s.config.extensions_allow_private,
        timeout: left.min(LONGEST),
        max_answer: MAX_BODY,
        user_agent: "work-app/1",
        keep_headers: SHOWN,
    })
    .await;
    match sent {
        Ok(r) => {
            let (body, encoding) = match String::from_utf8(r.body) {
                Ok(t) => (t, "utf8"),
                Err(e) => (B64.encode(e.into_bytes()), "base64"),
            };
            let headers: serde_json::Map<String, Value> = r
                .headers
                .into_iter()
                .map(|(k, v)| (k, Value::String(v)))
                .collect();
            answer(
                r.status,
                json!({"headers": headers, "body": body, "bodyEncoding": encoding}),
            )
        }
        Err(SendError::TimedOut) => answer(504, Value::Null),
        Err(SendError::Refused(_)) => answer(403, json!({"error": "the address is not allowed"})),
        Err(SendError::Failed(m)) => {
            tracing::warn!(app = %who.ext_id, "egress failed: {m}");
            answer(502, json!({"error": "the host did not answer"}))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(url: &str, approved: &[&str], http: bool) -> bool {
        let approved: Vec<String> = approved.iter().map(|s| (*s).to_owned()).collect();
        origin_allowed(&Url::parse(url).unwrap(), &approved, http)
    }

    #[test]
    fn only_the_approved_origin_matches() {
        let a = ["https://api.example.com"];
        assert!(ok("https://api.example.com/v1/x?y=1", &a, false));
        assert!(
            ok("https://API.EXAMPLE.COM/", &a, false),
            "case is not a difference"
        );
        assert!(
            ok("https://api.example.com:443/", &a, false),
            "the default port is the port"
        );
        for refused in [
            "https://example.com/",
            "https://evil.api.example.com/",
            "https://api.example.com.evil.test/",
            "https://api.example.com./",
            "https://api.example.com:8443/",
            "http://api.example.com/",
            "https://api.example.net/",
            "https://api.example.com@evil.test/",
        ] {
            assert!(!ok(refused, &a, false), "{refused}");
        }
        assert!(!ok("https://api.example.com/", &[], false));
    }

    #[test]
    fn a_port_is_part_of_the_origin() {
        let a = ["https://api.example.com:8443"];
        assert!(ok("https://api.example.com:8443/x", &a, false));
        assert!(!ok("https://api.example.com/x", &a, false));
        assert!(!ok("https://api.example.com:9443/x", &a, false));
    }

    #[test]
    fn ip_addresses_are_compared_as_addresses_not_as_spellings() {
        let a = ["https://203.0.113.7"];
        assert!(ok("https://203.0.113.7/", &a, false));
        // The parser reads these as the same address, so they are the same origin, and no other is.
        assert!(ok("https://0xcb.0.113.7/", &a, false));
        assert!(!ok("https://203.0.113.8/", &a, false));
        assert!(!ok("https://203.0.113.7.evil.test/", &a, false));
    }

    #[test]
    fn http_matches_only_where_the_instance_allows_it() {
        let a = ["https://api.example.com"];
        assert!(!ok("http://api.example.com/", &a, false));
        // Same host and port as approved, so `http` on port 443 would be the only match: the default
        // ports differ, which is why an instance that tries things out approves the port it uses.
        let b = ["https://127.0.0.1:8099"];
        assert!(ok("http://127.0.0.1:8099/x", &b, true));
        assert!(!ok("http://127.0.0.1:8099/x", &b, false));
        assert!(!ok("http://127.0.0.1:8100/x", &b, true));
    }

    #[test]
    fn a_secret_goes_into_a_header_and_nowhere_else() {
        let mut secrets = BTreeMap::new();
        secrets.insert("apikey".to_owned(), "sk-test-0001".to_owned());
        let s = |v: &str| substitute(v, &secrets, &Default::default());
        assert_eq!(
            s("Bearer {{secret.apikey}}").unwrap(),
            "Bearer sk-test-0001"
        );
        assert_eq!(
            s("{{secret.apikey}}:{{secret.apikey}}").unwrap(),
            "sk-test-0001:sk-test-0001"
        );
        assert_eq!(
            s("no placeholder, {{ nor this }}").unwrap(),
            "no placeholder, {{ nor this }}"
        );
        // What is not a set secret is an error, and the error does not carry a value.
        for bad in [
            "{{secret.missing}}",
            "{{secret.apikey",
            "{{secret.}}",
            "{{secret.apikey }}",
        ] {
            let e = s(bad).unwrap_err();
            assert!(!e.contains("sk-test"), "{e}");
        }
        // Not in the address, not in a body (in whatever encoding), only in a header.
        let r = |v: Value| parse(&v).map(|_| ());
        assert!(r(json!({"url": "https://a.test/?k={{secret.apikey}}"})).is_err());
        assert!(r(json!({"url": "https://a.test/{{secret.apikey}}"})).is_err());
        assert!(r(
            json!({"method": "POST", "url": "https://a.test/", "body": "k={{secret.apikey}}"})
        )
        .is_err());
        let b64 = B64.encode("x{{secret.apikey}}");
        assert!(r(json!({"method": "POST", "url": "https://a.test/", "body": b64, "bodyEncoding": "base64"})).is_err());
        assert!(r(json!({"url": "https://a.test/", "headers": {"authorization": "Bearer {{secret.apikey}}"}})).is_ok());
    }

    #[test]
    fn requests_are_checked_before_they_go_anywhere() {
        let r = |v: Value| parse(&v).map(|_| ());
        assert!(r(json!({"url": "https://a.test/"})).is_ok());
        assert!(r(json!({"method": "post", "url": "https://a.test/", "body": "x", "headers": {"Content-Type": "text/plain", "Authorization": "t"}})).is_ok());
        assert!(r(json!({"method": "CONNECT", "url": "https://a.test/"})).is_err());
        assert!(r(json!({"method": "GET", "url": "https://a.test/", "body": "x"})).is_err());
        assert!(r(json!({"method": "POST", "url": "https://a.test/", "body": "!!", "bodyEncoding": "base64"})).is_err());
        assert!(
            r(json!({"url": "https://a.test/", "headers": {"x-work-signature": "x"}})).is_err()
        );
        for h in [
            "Host",
            "Cookie",
            "Content-Length",
            "Transfer-Encoding",
            "Proxy-Authorization",
            "X-Forwarded-For",
            "Sec-Fetch-Site",
            "User-Agent",
        ] {
            assert!(
                r(json!({"url": "https://a.test/", "headers": {h: "x"}})).is_err(),
                "{h}"
            );
        }
        assert!(r(json!({"url": "https://a.test/", "headers": {"x": "a\nb"}})).is_err());
        assert!(r(json!({"url": "https://a.test/", "headers": {"bad name": "x"}})).is_err());
        let many: serde_json::Map<String, Value> =
            (0..21).map(|i| (format!("x-{i}"), json!("v"))).collect();
        assert!(r(json!({"url": "https://a.test/", "headers": many})).is_err());
        assert!(r(
            json!({"method": "POST", "url": "https://a.test/", "body": "x".repeat(MAX_BODY + 1)})
        )
        .is_err());
        assert!(r(json!({})).is_err());
    }
}
