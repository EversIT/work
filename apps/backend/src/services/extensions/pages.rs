//! Pages of apps: the short-lived address a frame is given, and the files behind it.
//!
//! A frame navigation carries no bearer token, so the address holds a signed token instead. It proves
//! only "this installation of this package, until then", not a person; package files are not secret.
//! The token is bound to the package (not to one file) because a page loads its own scripts through
//! the same address. The server checks on every request that the installation is still there, still
//! enabled, and still on that package.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use bytes::Bytes;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use uuid::Uuid;

use super::{package, sign::sha256_hex, ExtError};

/// How long a page address works. A page that stays open longer keeps what it has loaded; only a
/// file it asks for later needs a new address.
pub const TOKEN_SECONDS: i64 = 10 * 60;

/// The key for page tokens, derived so the server secret itself is never used for two purposes.
fn key(secret: &[u8]) -> [u8; 32] {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret).expect("any key length");
    mac.update(b"work-app-ui-v1");
    mac.finalize().into_bytes().into()
}

fn mac(secret: &[u8], payload: &[u8]) -> Hmac<Sha256> {
    let mut m = Hmac::<Sha256>::new_from_slice(&key(secret)).expect("any key length");
    m.update(payload);
    m
}

/// `installation | package | expires` and its MAC, as one URL-safe segment.
pub fn mint(secret: &[u8], installation: Uuid, package: Uuid, expires_at: i64) -> String {
    let mut payload = Vec::with_capacity(40);
    payload.extend_from_slice(installation.as_bytes());
    payload.extend_from_slice(package.as_bytes());
    payload.extend_from_slice(&expires_at.to_be_bytes());
    let tag = mac(secret, &payload).finalize().into_bytes();
    format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(&payload),
        URL_SAFE_NO_PAD.encode(tag)
    )
}

/// The installation and package a token names, if it is genuine and not expired.
pub fn verify(secret: &[u8], token: &str, now: i64) -> Option<(Uuid, Uuid)> {
    let (p, t) = token.split_once('.')?;
    let payload = URL_SAFE_NO_PAD.decode(p).ok()?;
    let tag = URL_SAFE_NO_PAD.decode(t).ok()?;
    if payload.len() != 40 {
        return None;
    }
    // Constant time.
    mac(secret, &payload).verify_slice(&tag).ok()?;
    let installation = Uuid::from_slice(&payload[..16]).ok()?;
    let package = Uuid::from_slice(&payload[16..32]).ok()?;
    let expires = i64::from_be_bytes(payload[32..40].try_into().ok()?);
    (now <= expires).then_some((installation, package))
}

pub type UiFiles = BTreeMap<String, (&'static str, Bytes)>;

const CACHE_PACKAGES: usize = 8;
/// The pages of the packages used lately, by package hash. A new version has a new hash, so an update
/// never meets stale files.
static CACHE: Mutex<Vec<(String, Arc<UiFiles>)>> = Mutex::new(Vec::new());

fn cached(sha: &str) -> Option<Arc<UiFiles>> {
    let mut c = CACHE.lock().ok()?;
    let at = c.iter().position(|(k, _)| k == sha)?;
    let hit = c.remove(at);
    let files = hit.1.clone();
    c.push(hit);
    Some(files)
}

fn remember(sha: &str, files: Arc<UiFiles>) {
    if let Ok(mut c) = CACHE.lock() {
        c.retain(|(k, _)| k != sha);
        c.push((sha.to_owned(), files));
        while c.len() > CACHE_PACKAGES {
            c.remove(0);
        }
    }
}

/// The servable files of a package, from the cache or read from `bytes`. The bytes must be the
/// package the hash names; they come from file storage, which is not trusted blindly.
pub async fn files(
    sha: &str,
    bytes: impl std::future::Future<Output = Result<Bytes, crate::error::ApiError>>,
) -> Result<Arc<UiFiles>, crate::error::ApiError> {
    if let Some(f) = cached(sha) {
        return Ok(f);
    }
    let bytes = bytes.await?;
    if sign_hash(&bytes) != sha {
        return Err(crate::error::ApiError::Internal(Box::new(
            std::io::Error::other("a stored package does not match its hash"),
        )));
    }
    let read = tokio::task::spawn_blocking(move || package::ui_files(&bytes))
        .await
        .map_err(|e| crate::error::ApiError::Internal(Box::new(e)))?;
    let f = Arc::new(read.map_err(|e: ExtError| {
        crate::error::ApiError::Internal(Box::new(std::io::Error::other(e.to_string())))
    })?);
    remember(sha, f.clone());
    Ok(f)
}

fn sign_hash(b: &[u8]) -> String {
    sha256_hex(b)
}

/// Keys of the app's storage: 1 to 128 characters of `A-Za-z0-9._:/-`.
pub fn valid_key(k: &str) -> bool {
    (1..=128).contains(&k.len())
        && k.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '/' | '-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_names_what_it_was_made_for() {
        let (i, p) = (Uuid::new_v4(), Uuid::new_v4());
        let t = mint(b"secret", i, p, 1000);
        assert_eq!(verify(b"secret", &t, 999), Some((i, p)));
        assert_eq!(verify(b"secret", &t, 1000), Some((i, p)));
        assert_eq!(verify(b"secret", &t, 1001), None, "expired");
        assert_eq!(verify(b"other", &t, 999), None, "another server");
        assert!(!t.contains('/') && !t.contains('+'));
    }

    #[test]
    fn a_changed_token_is_refused() {
        let t = mint(b"secret", Uuid::new_v4(), Uuid::new_v4(), 1000);
        let (p, m) = t.split_once('.').unwrap();
        // a different installation with the old tag
        let mut raw = URL_SAFE_NO_PAD.decode(p).unwrap();
        raw[0] ^= 1;
        let forged = format!("{}.{}", URL_SAFE_NO_PAD.encode(raw), m);
        assert_eq!(verify(b"secret", &forged, 1), None);
        // later expiry
        let mut raw = URL_SAFE_NO_PAD.decode(p).unwrap();
        raw[39] = 0xff;
        let longer = format!("{}.{}", URL_SAFE_NO_PAD.encode(raw), m);
        assert_eq!(verify(b"secret", &longer, 1), None);
        for junk in ["", ".", "a.b", "....", "AAAA.AAAA"] {
            assert_eq!(verify(b"secret", junk, 1), None);
        }
    }

    #[test]
    fn keys() {
        assert!(valid_key("a/b:c-d.e_f"));
        assert!(!valid_key(""));
        assert!(!valid_key("a b"));
        assert!(!valid_key(&"a".repeat(129)));
    }
}
