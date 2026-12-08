//! The address a request came from, for rate limits, lock-outs and the session list.
//!
//! The backend is only reached through proxies: the frontend's own (Next.js) and often a
//! TLS-terminating reverse proxy in front of that. Each proxy appends the address it saw to
//! `X-Forwarded-For`, so the entry written by the outermost trusted proxy is the client. With
//! `hops` trusted proxies that is the `hops`-th entry from the right; entries further left were
//! sent by the client and cannot be trusted.

use std::net::SocketAddr;

use axum::http::HeaderMap;

use crate::config::Config;

pub fn client_ip(config: &Config, headers: &HeaderMap, peer: SocketAddr) -> String {
    from_forwarded(config.trusted_proxy_hops, headers, peer)
}

fn from_forwarded(hops: usize, headers: &HeaderMap, peer: SocketAddr) -> String {
    if hops == 0 {
        return peer.ip().to_string();
    }
    let entries: Vec<&str> = headers
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .collect();
    // Fewer entries than trusted proxies: the request skipped the outer ones (e.g. a direct call
    // to the frontend), so the leftmost entry is the client as the inner proxy saw it.
    match entries.len() {
        0 => peer.ip().to_string(),
        n => entries[n.saturating_sub(hops)].to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(hops: usize, xff: &[&str]) -> String {
        let mut h = HeaderMap::new();
        for v in xff {
            h.append("x-forwarded-for", v.parse().unwrap());
        }
        from_forwarded(hops, &h, "127.0.0.1:1".parse().unwrap())
    }

    #[test]
    fn picks_the_entry_of_the_outermost_trusted_proxy() {
        assert_eq!(ip(0, &["203.0.113.9"]), "127.0.0.1", "not trusted");
        assert_eq!(ip(1, &[]), "127.0.0.1");
        assert_eq!(ip(1, &["203.0.113.9"]), "203.0.113.9");
        // A client can prepend anything; only the entries the proxies added count.
        assert_eq!(ip(1, &["6.6.6.6, 203.0.113.9"]), "203.0.113.9");
        // Reverse proxy -> frontend -> backend: the frontend appends the reverse proxy's address.
        assert_eq!(ip(2, &["6.6.6.6, 203.0.113.9, 10.0.0.2"]), "203.0.113.9");
        assert_eq!(ip(2, &["203.0.113.9", "10.0.0.2"]), "203.0.113.9");
        assert_eq!(ip(3, &["203.0.113.9"]), "203.0.113.9");
    }
}
