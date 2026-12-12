//! Which version runs, and whether a newer one was released.
//!
//! The running version comes from the image (`WORK_VERSION`, set from the release tag). With
//! `WORK_UPDATE_CHECK=true` (off by default: the request reaches a third party), the server asks
//! GitHub for the newest release at start and then twice a day. The request carries nothing about the instance (a fixed user agent, no
//! identifiers, no counts); only administrators are shown the result.

use std::sync::RwLock;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use utoipa::ToSchema;

use crate::state::AppState;

/// Where releases are published.
pub const RELEASES: &str = "https://api.github.com/repos/EversIT/work/releases/latest";
const EVERY: Duration = Duration::from_secs(12 * 3600);

#[derive(Clone, Serialize, ToSchema)]
pub struct Release {
    /// `0.2.0`
    pub version: String,
    /// The release notes.
    pub url: String,
    pub published_at: Option<DateTime<Utc>>,
    /// When the server last asked.
    pub checked_at: DateTime<Utc>,
}

static LATEST: RwLock<Option<Release>> = RwLock::new(None);

/// The newest release the server knows of.
pub fn latest() -> Option<Release> {
    LATEST.read().ok().and_then(|l| l.clone())
}

/// A version as numbers (`1.2.3`, a pre-release such as `1.2.3-rc.1` sorts before `1.2.3`);
/// `None` for builds that are not releases (`dev`, `dev-1a2b3c4`).
fn parse(v: &str) -> Option<([u64; 3], bool)> {
    let v = v.strip_prefix('v').unwrap_or(v);
    let (core, pre) = match v.split_once('-') {
        Some((c, _)) => (c, true),
        None => (v.split('+').next()?, false),
    };
    let mut parts = core.split('.').map(|p| p.parse::<u64>().ok());
    let n = [parts.next()??, parts.next()??, parts.next()??];
    if parts.next().is_some() {
        return None;
    }
    Some((n, pre))
}

/// Is `latest` a newer release than `current`? Builds that are not releases never are behind.
pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse(latest), parse(current)) {
        (Some((l, l_pre)), Some((c, c_pre))) => l > c || (l == c && c_pre && !l_pre),
        _ => false,
    }
}

/// What the GitHub API says about the newest release, if it is one to offer.
fn release_from(v: &Value) -> Option<Release> {
    if v["draft"].as_bool() == Some(true) || v["prerelease"].as_bool() == Some(true) {
        return None;
    }
    let tag = v["tag_name"].as_str()?;
    let version = crate::config::version_from(Some(tag));
    parse(&version)?;
    let url = v["html_url"].as_str()?;
    if !url.starts_with("https://github.com/") {
        return None;
    }
    Some(Release {
        version,
        url: url.to_owned(),
        published_at: v["published_at"].as_str().and_then(|d| d.parse().ok()),
        checked_at: Utc::now(),
    })
}

async fn fetch() -> Result<Option<Release>, reqwest::Error> {
    let v: Value = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("work-update-check")
        .build()?
        .get(RELEASES)
        .header("accept", "application/vnd.github+json")
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(release_from(&v))
}

/// Asks for the newest release now and then, if the instance allows it.
pub async fn run(s: AppState) {
    if !s.config.update_check {
        return;
    }
    loop {
        match fetch().await {
            Ok(Some(r)) => {
                if let Ok(mut l) = LATEST.write() {
                    *l = Some(r);
                }
            }
            Ok(None) => {}
            Err(e) => tracing::debug!(error = %e.without_url(), "update check failed"),
        }
        tokio::time::sleep(EVERY).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn versions_compare_as_numbers() {
        assert!(is_newer("0.10.0", "0.9.3"));
        assert!(is_newer("v1.0.0", "0.9.9"));
        assert!(is_newer("1.2.0", "1.2.0-rc.1"));
        assert!(!is_newer("1.2.0", "1.2.0"));
        assert!(!is_newer("1.1.9", "1.2.0"));
        assert!(!is_newer("1.2.0-rc.2", "1.2.0"));
        // Builds that are not releases are never told to update.
        assert!(!is_newer("9.9.9", "dev"));
        assert!(!is_newer("9.9.9", "dev-1a2b3c4"));
        assert!(!is_newer("9.9.9", "nightly-20261212-1a2b3c4"));
        assert!(!is_newer("not.a.version", "1.0.0"));
    }

    #[test]
    fn only_real_releases_are_offered() {
        let good = json!({"tag_name": "v0.2.0", "html_url": "https://github.com/EversIT/work/releases/tag/v0.2.0",
                          "published_at": "2026-12-10T10:00:00Z", "draft": false, "prerelease": false});
        let r = release_from(&good).unwrap();
        assert_eq!(r.version, "0.2.0");
        assert!(r.published_at.is_some());
        for bad in [
            json!({"tag_name": "v0.3.0", "html_url": "https://github.com/x", "prerelease": true}),
            json!({"tag_name": "v0.3.0", "html_url": "https://github.com/x", "draft": true}),
            json!({"tag_name": "nightly", "html_url": "https://github.com/x"}),
            json!({"tag_name": "v0.3.0", "html_url": "javascript:alert(1)"}),
            json!({"html_url": "https://github.com/x"}),
        ] {
            assert!(release_from(&bad).is_none(), "{bad}");
        }
    }
}
