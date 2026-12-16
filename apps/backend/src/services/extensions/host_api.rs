//! The one way an app reaches the API: as the person who is using it, within the scopes it was granted.
//!
//! A page does it through `bridge.api(...)` (`POST /apps/{id}/api`), a module that runs in the instance
//! through its host call `api`. Both end here, so the deny-by-default table (`api_scopes`), the grant check,
//! the size limits and the audit of changes cannot drift apart.

use std::{collections::BTreeMap, net::SocketAddr};

use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{header, HeaderValue, Request},
};
use serde_json::{json, Value};
use tower::ServiceExt;
use uuid::Uuid;

use super::api_scopes::{self, Refused};
use crate::{
    error::{ApiError, ApiResult},
    routes::admin::audit,
    security::auth::ServicePrincipal,
    state::AppState,
};

/// A request or an answer may be this large.
pub const API_BODY_BYTES: usize = 1024 * 1024;

/// The person the app acts for: their own session and where the call came from, nothing else of the
/// incoming request.
#[derive(Clone)]
pub struct Person {
    pub id: Uuid,
    pub authorization: Option<HeaderValue>,
    pub forwarded_for: Vec<HeaderValue>,
    pub peer: SocketAddr,
    /// The account of the app itself (`identity:service`), used where no person is present. There is then no
    /// session to pass on: work vouches for the account in process.
    pub service: bool,
}

impl Person {
    /// The account an app acts with when nobody is there.
    pub fn service(id: Uuid) -> Self {
        Self {
            id,
            authorization: None,
            forwarded_for: Vec::new(),
            peer: SocketAddr::from(([127, 0, 0, 1], 0)),
            service: true,
        }
    }
}

/// The installation that asks.
pub struct Asker<'a> {
    pub ext_id: &'a str,
    pub version: &'a str,
    pub granted: &'a [String],
}

/// Where the question came from, for the audit log.
#[derive(Clone, Copy)]
pub enum Via {
    Page,
    Module,
}

pub struct Question {
    pub method: String,
    pub path: String,
    pub query: Option<BTreeMap<String, Value>>,
    pub body: Option<Value>,
}

/// Asks the API on behalf of `who`. Refusals are errors (`Forbidden` for what is not offered or not
/// granted, `BadRequest` for what is malformed); an answer of the API itself, whatever its status, is `Ok`.
pub async fn dispatch(
    s: &AppState,
    asker: &Asker<'_>,
    who: &Person,
    q: Question,
    via: Via,
) -> ApiResult<(u16, Value)> {
    let method = q.method.to_ascii_uppercase();
    let entry = api_scopes::find(&method, &q.path).map_err(|r| match r {
        Refused::BadPath => ApiError::BadRequest("invalid: the path is not allowed".into()),
        Refused::NotOffered => ApiError::Forbidden,
    })?;
    // The grant is read from the database; the app holds all of them or the call is refused.
    if entry
        .scopes
        .iter()
        .any(|sc| !asker.granted.iter().any(|g| g == sc))
    {
        return Err(ApiError::Forbidden);
    }
    if q.body.is_some() && method == "GET" {
        return Err(ApiError::BadRequest("invalid: a GET has no body".into()));
    }

    let mut uri = q.path.clone();
    if let Some(query) = &q.query {
        let mut ser = url::form_urlencoded::Serializer::new(String::new());
        for (k, v) in query {
            if k.is_empty() || k.len() > 100 {
                return Err(ApiError::BadRequest("invalid: a query name".into()));
            }
            match v {
                Value::String(t) if t.len() <= 2000 => ser.append_pair(k, t),
                Value::Number(n) => ser.append_pair(k, &n.to_string()),
                Value::Bool(b) => ser.append_pair(k, &b.to_string()),
                _ => return Err(ApiError::BadRequest("invalid: a query value".into())),
            };
        }
        let query = ser.finish();
        if !query.is_empty() {
            uri = format!("{uri}?{query}");
        }
    }
    let payload = match &q.body {
        Some(b) => {
            let bytes = serde_json::to_vec(b).map_err(|e| ApiError::BadRequest(e.to_string()))?;
            if bytes.len() > API_BODY_BYTES {
                return Err(ApiError::BadRequest(
                    "too_large: a body is at most 1 MiB".into(),
                ));
            }
            bytes
        }
        None => Vec::new(),
    };

    // Changes are written down before they happen: which app, for which person, doing what. Questions
    // are not, or a polling panel would fill the log.
    if !api_scopes::only_asks(entry) {
        audit(
            s,
            who.id,
            "extension.api",
            Some(asker.ext_id.to_owned()),
            json!({
                "app": asker.ext_id, "version": asker.version, "method": method, "path": q.path,
                "via": match via { Via::Page => "page", Via::Module => "module" },
                "asService": who.service,
            }),
        )
        .await?;
    }

    let router = s
        .api_router
        .get()
        .cloned()
        .ok_or_else(|| ApiError::Internal(Box::new(std::io::Error::other("no router"))))?
        .with_state(s.clone());
    let mut req = Request::builder().method(method.as_str()).uri(&uri);
    if let Some(a) = &who.authorization {
        req = req.header(header::AUTHORIZATION, a);
    }
    for v in &who.forwarded_for {
        req = req.header("x-forwarded-for", v);
    }
    if q.body.is_some() {
        req = req.header(header::CONTENT_TYPE, "application/json");
    }
    let mut req = req
        .body(Body::from(payload))
        .map_err(|e| ApiError::Internal(Box::new(e)))?;
    req.extensions_mut().insert(ConnectInfo(who.peer));
    if who.service {
        req.extensions_mut().insert(ServicePrincipal(who.id));
    }
    // The router cannot fail: its errors are answers.
    let resp = router.oneshot(req).await.unwrap_or_else(|e| match e {});
    let status = resp.status().as_u16();
    let bytes = axum::body::to_bytes(resp.into_body(), API_BODY_BYTES)
        .await
        .map_err(|_| ApiError::BadRequest("too_large: the answer is over 1 MiB".into()))?;
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()))
    };
    Ok((status, body))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A module must not be able to call itself, or another app's module, and so use up the places
    /// where modules run: `app.call` and `api.request` are not part of what an app may reach.
    #[test]
    fn an_app_cannot_reach_the_calls_of_apps() {
        for (m, p) in [
            ("POST", "/apps/00000000-0000-0000-0000-000000000000/call"),
            ("POST", "/apps/00000000-0000-0000-0000-000000000000/api"),
            ("POST", "/apps/00000000-0000-0000-0000-000000000000/hooks/x"),
        ] {
            assert!(api_scopes::find(m, p).is_err(), "{p}");
        }
    }
}
