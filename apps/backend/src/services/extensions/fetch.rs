//! Reading from a repository over the network: https only (unless the administrator allows http for
//! a test setup), public addresses only, a hard cap on the bytes, and redirects followed by hand so
//! that every hop is checked again. GitHub Releases, for one, answer a download with a redirect.

use std::time::Duration;

use reqwest::{redirect::Policy, Url};

use super::ExtError;
use crate::security::ssrf;

const MAX_REDIRECTS: usize = 3;
/// Shorter than the server's 30 s limit for a request, so a slow repository ends as a clear error here
/// instead of a timeout of the whole request.
const TIMEOUT: Duration = Duration::from_secs(25);

#[derive(Clone, Copy)]
pub struct Rules {
    pub allow_private: bool,
    pub allow_http: bool,
}

fn fail(msg: &str) -> ExtError {
    ExtError::Fetch(msg.into())
}

/// GET `url` and return at most `max` bytes; more is an error, not a cut-off.
pub async fn get(url: &str, max: usize, rules: Rules) -> Result<Vec<u8>, ExtError> {
    let mut url =
        ssrf::validate_url(url, rules.allow_http).map_err(|e| ExtError::Fetch(e.to_string()))?;
    for _ in 0..=MAX_REDIRECTS {
        let addr = ssrf::resolve_checked(&url, rules.allow_private)
            .await
            .map_err(|e| ExtError::Fetch(e.to_string()))?;
        let mut builder = reqwest::Client::builder()
            .redirect(Policy::none())
            .timeout(TIMEOUT)
            .user_agent("work-extensions/1");
        if let Some(url::Host::Domain(host)) = url.host() {
            builder = builder.resolve(host, addr); // the connection goes to the address that was checked
        }
        let client = builder
            .build()
            .map_err(|_| fail("could not set up the request"))?;
        let mut resp = client
            .get(url.clone())
            .send()
            .await
            .map_err(|e| ExtError::Fetch(format!("request failed: {}", e.without_url())))?;

        if resp.status().is_redirection() {
            let next = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| fail("a redirect without a location"))?;
            // The next hop passes the same checks as the first (scheme, public address).
            let next = url
                .join(next)
                .map_err(|_| fail("a redirect to an invalid address"))?;
            url = ssrf::validate_url(next.as_str(), rules.allow_http)
                .map_err(|e| ExtError::Fetch(e.to_string()))?;
            continue;
        }
        if !resp.status().is_success() {
            return Err(ExtError::Fetch(format!(
                "the server answered {}",
                resp.status().as_u16()
            )));
        }
        if resp.content_length().is_some_and(|n| n > max as u64) {
            return Err(ExtError::Fetch("the answer is larger than allowed".into()));
        }
        let mut body = Vec::new();
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| ExtError::Fetch(format!("reading failed: {}", e.without_url())))?
        {
            if body.len() + chunk.len() > max {
                return Err(ExtError::Fetch("the answer is larger than allowed".into()));
            }
            body.extend_from_slice(&chunk);
        }
        return Ok(body);
    }
    Err(fail("too many redirects"))
}

/// The address of a repository's index: a folder or the file itself.
pub fn index_url(input: &str) -> Result<Url, ExtError> {
    let mut url =
        Url::parse(input.trim()).map_err(|_| ExtError::Invalid("not a valid address".into()))?;
    url.set_fragment(None);
    url.set_query(None);
    if !url.path().ends_with(".json") {
        if !url.path().ends_with('/') {
            let p = format!("{}/", url.path());
            url.set_path(&p);
        }
        url = url
            .join("repository.json")
            .map_err(|_| ExtError::Invalid("not a valid address".into()))?;
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::index_url;

    #[test]
    fn a_folder_or_a_file_names_the_index() {
        for (given, want) in [
            (
                "https://example.com/apps",
                "https://example.com/apps/repository.json",
            ),
            (
                "https://example.com/apps/",
                "https://example.com/apps/repository.json",
            ),
            (
                "https://example.com/apps/repository.json",
                "https://example.com/apps/repository.json",
            ),
            ("https://example.com", "https://example.com/repository.json"),
            (
                "https://example.com/apps/?x=1#top",
                "https://example.com/apps/repository.json",
            ),
        ] {
            assert_eq!(index_url(given).unwrap().as_str(), want, "{given}");
        }
        assert!(index_url("not a url").is_err());
    }
}
