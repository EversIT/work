//! The one way work sends a request on behalf of an app: to the app's own server (`runtime.rs`) or, for a
//! module, to a host it was allowed to reach (`egress.rs`).
//!
//! Whatever the target: it passes the address checks everything else work fetches passes (https unless the
//! instance allows http, no credentials, no private address unless the instance allows it), the connection
//! goes to the address that was checked (so a name cannot change its mind between check and use), redirects
//! are never followed, and the answer is read in chunks up to a cap.

use std::time::Duration;

use reqwest::{redirect::Policy, Method, Url};

use crate::security::ssrf::{self, WebhookError};

pub struct Outgoing<'a> {
    pub method: Method,
    pub url: &'a str,
    /// Exactly the headers to send; nothing is added but what the transport itself needs.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub allow_http: bool,
    pub allow_private: bool,
    pub timeout: Duration,
    pub max_answer: usize,
    pub user_agent: &'static str,
    /// The answer's headers to give back (lower case); the rest are dropped.
    pub keep_headers: &'static [&'static str],
}

pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

#[derive(Debug)]
pub enum SendError {
    /// The target is not allowed (address checks).
    Refused(String),
    /// The target was allowed but the request did not work out.
    Failed(String),
    /// The target did not answer in time.
    TimedOut,
}

impl From<WebhookError> for SendError {
    fn from(e: WebhookError) -> Self {
        SendError::Refused(e.to_string())
    }
}

pub async fn send(o: Outgoing<'_>) -> Result<Reply, SendError> {
    let url: Url = ssrf::validate_url(o.url, o.allow_http)?;
    let addr = ssrf::resolve_checked(&url, o.allow_private).await?;
    let mut builder = reqwest::Client::builder()
        .redirect(Policy::none())
        .timeout(o.timeout)
        .user_agent(o.user_agent);
    if let Some(url::Host::Domain(host)) = url.host() {
        builder = builder.resolve(host, addr);
    }
    let client = builder
        .build()
        .map_err(|_| SendError::Failed("could not set up the request".into()))?;
    let mut request = client.request(o.method, url);
    for (k, v) in &o.headers {
        request = request.header(k.as_str(), v.as_str());
    }
    let mut resp = request.body(o.body).send().await.map_err(|e| {
        if e.is_timeout() {
            SendError::TimedOut
        } else {
            SendError::Failed(format!("no answer: {}", e.without_url()))
        }
    })?;
    let status = resp.status().as_u16();
    let headers = resp
        .headers()
        .iter()
        .filter(|(k, _)| o.keep_headers.contains(&k.as_str()))
        .filter_map(|(k, v)| Some((k.as_str().to_owned(), v.to_str().ok()?.to_owned())))
        .collect();
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| {
        if e.is_timeout() {
            SendError::TimedOut
        } else {
            SendError::Failed(format!("reading the answer failed: {}", e.without_url()))
        }
    })? {
        if body.len() + chunk.len() > o.max_answer {
            return Err(SendError::Failed(
                "the answer is larger than allowed".into(),
            ));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(Reply {
        status,
        headers,
        body,
    })
}
