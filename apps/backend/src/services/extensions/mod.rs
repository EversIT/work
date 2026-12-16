//! Extensions (apps) and the repositories they are installed from.
//!
//! The formats are defined by the work-extension-sdk (manifest, repository index, package, signing);
//! this module reads them. Trust is layered: an administrator pins the keys of a repository when
//! adding it, a release is installed only if its signature verifies against a pinned key, and what an
//! app may do is limited by the scopes the administrator agreed to, not by where it came from.
//!
//! This module only does the checking and the bookkeeping: nothing here runs an app.

pub mod api_scopes;
pub mod credentials;
pub mod egress;
pub mod events;
pub mod fetch;
pub mod host_api;
pub mod index;
pub mod lifecycle;
pub mod manifest;
pub mod media;
pub mod module;
pub mod notices;
pub mod outbound;
pub mod package;
pub mod pages;
pub mod repo;
pub mod runtime;
pub mod service_account;
pub mod sign;
pub mod updates;
pub mod verify;
pub mod wasm;

/// A package may be at most this large, packed.
pub const MAX_PACKAGE_BYTES: usize = 50 * 1024 * 1024;
/// A repository index may be at most this large.
pub const MAX_INDEX_BYTES: usize = 2 * 1024 * 1024;

/// What can go wrong while reading something from a repository. The text is meant for an administrator.
#[derive(Debug, thiserror::Error)]
pub enum ExtError {
    /// The thing is wrong: a rule of the format is broken.
    #[error("{0}")]
    Invalid(String),
    /// The signature, hash or key does not check out.
    #[error("{0}")]
    Untrusted(String),
    /// The repository could not be reached or answered something unusable.
    #[error("{0}")]
    Fetch(String),
}

pub fn invalid(msg: impl Into<String>) -> ExtError {
    ExtError::Invalid(msg.into())
}

#[cfg(test)]
pub(crate) mod testkit {
    //! Builds repositories and packages at run time, signed with keys made for the test.

    use base64::{engine::general_purpose::STANDARD, Engine};
    use ed25519_dalek::{Signer, SigningKey};
    use flate2::{write::GzEncoder, Compression};
    use serde_json::{json, Value};

    use super::sign::{sha256_hex, statement};
    use crate::security::auth::os_random;

    pub fn signing_key() -> SigningKey {
        let mut seed = [0u8; 32];
        os_random(&mut seed);
        SigningKey::from_bytes(&seed)
    }

    pub fn public_b64(k: &SigningKey) -> String {
        STANDARD.encode(k.verifying_key().to_bytes())
    }

    pub fn manifest(id: &str, version: &str) -> Value {
        json!({
            "schemaVersion": 1, "id": id, "name": "Test app", "version": version,
            "description": "A test app.", "author": {"name": "Tester"}, "license": "MIT",
            "compatibility": {"work": ">=0.1.0"},
            "runtime": {"type": "ui", "ui": {}},
            "scopes": [{"scope": "ui:contribute", "reason": "Shows a panel."}],
            "contributes": {"issuePanels": [{"id": "p", "title": "P", "entry": "ui/p.html"}]}
        })
    }

    /// A `.workext`: `./manifest.json`, `./ui/p.html`, as `work-ext build` writes them.
    pub fn package(manifest: &Value) -> Vec<u8> {
        package_with(manifest, |_| {})
    }

    pub fn package_with(
        manifest: &Value,
        extra: impl FnOnce(&mut tar::Builder<GzEncoder<Vec<u8>>>),
    ) -> Vec<u8> {
        let mut b = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::default()));
        add(&mut b, "./manifest.json", manifest.to_string().as_bytes());
        add(&mut b, "./ui/p.html", b"<p>hi</p>");
        extra(&mut b);
        b.into_inner().unwrap().finish().unwrap()
    }

    pub fn add(b: &mut tar::Builder<GzEncoder<Vec<u8>>>, path: &str, data: &[u8]) {
        let mut h = tar::Header::new_gnu();
        // Written into the header as it is, so tests can name paths the builder would refuse.
        let name = path.as_bytes();
        h.as_old_mut().name[..name.len()].copy_from_slice(name);
        h.set_size(data.len() as u64);
        h.set_mode(0o644);
        h.set_entry_type(tar::EntryType::Regular);
        h.set_cksum();
        b.append(&h, data).unwrap();
    }

    pub fn add_link(b: &mut tar::Builder<GzEncoder<Vec<u8>>>, path: &str, target: &str) {
        let mut h = tar::Header::new_gnu();
        h.as_old_mut().name[..path.len()].copy_from_slice(path.as_bytes());
        h.as_old_mut().linkname[..target.len()].copy_from_slice(target.as_bytes());
        h.set_size(0);
        h.set_entry_type(tar::EntryType::Symlink);
        h.set_cksum();
        b.append(&h, &b""[..]).unwrap();
    }

    /// A release entry for `bytes`, signed by `key`.
    pub fn release(key: &SigningKey, key_id: &str, id: &str, version: &str, bytes: &[u8]) -> Value {
        let hash = sha256_hex(bytes);
        let sig = key.sign(&statement(id, version, &hash));
        json!({
            "version": version, "url": format!("releases/{id}-{version}.workext"), "sha256": hash, "size": bytes.len(),
            "signature": {"keyId": key_id, "value": STANDARD.encode(sig.to_bytes())},
            "published": "2026-12-15T12:00:00Z"
        })
    }

    pub fn index(
        repo_id: &str,
        key: &SigningKey,
        key_id: &str,
        extensions: Vec<Value>,
        revoked: Vec<Value>,
    ) -> Value {
        json!({
            "schemaVersion": 1, "id": repo_id, "name": format!("Repo {repo_id}"),
            "maintainer": {"name": "Tester"}, "updated": "2026-12-15T12:00:00Z",
            "keys": [{"id": key_id, "alg": "ed25519", "publicKey": public_b64(key), "status": "active"}],
            "extensions": extensions, "revoked": revoked
        })
    }

    pub fn extension(id: &str, releases: Vec<Value>) -> Value {
        json!({"id": id, "name": "Test app", "summary": "A test app.", "releases": releases})
    }
}

#[cfg(test)]
mod tests {
    use super::{
        manifest::{compatible, Manifest},
        package::inspect,
        sign::{self, sha256_hex, PublicKey},
        testkit::*,
    };
    use serde_json::json;

    fn err(r: Result<impl Sized, super::ExtError>) -> String {
        match r {
            Ok(_) => panic!("expected an error"),
            Err(e) => e.to_string(),
        }
    }

    #[test]
    fn a_package_made_the_way_the_sdk_does_is_accepted() {
        let m = manifest("com.example.tool", "1.2.3");
        let got = inspect(&package(&m)).unwrap();
        assert_eq!(got.manifest.id, "com.example.tool");
    }

    #[test]
    fn unsafe_entries_are_refused() {
        let m = manifest("com.example.tool", "1.0.0");
        let dotdot = package_with(&m, |b| add(b, "../evil", b"x"));
        assert!(err(inspect(&dotdot)).contains("not an allowed path"));
        let abs = package_with(&m, |b| add(b, "/etc/passwd", b"x"));
        assert!(err(inspect(&abs)).contains("not an allowed path"));
        let link = package_with(&m, |b| add_link(b, "ui/l", "/etc/passwd"));
        assert!(err(inspect(&link)).contains("plain file"));
        let twice = package_with(&m, |b| add(b, "ui/p.html", b"again"));
        assert!(err(inspect(&twice)).contains("twice"));
    }

    #[test]
    fn a_package_must_hold_what_its_manifest_names() {
        let mut m = manifest("com.example.tool", "1.0.0");
        m["icon"] = json!("icon.svg");
        assert!(err(inspect(&package(&m))).contains("icon.svg"));
        let none = package_with(&json!({}), |_| {});
        assert!(err(inspect(&none)).contains("manifest.json"));
    }

    #[test]
    fn a_decompression_bomb_stops_at_the_cap() {
        let m = manifest("com.example.tool", "1.0.0");
        // 210 MiB of zeroes compress to a few hundred KiB.
        let bomb = package_with(&m, |b| {
            let chunk = vec![0u8; 1024 * 1024];
            for i in 0..210 {
                add(b, &format!("ui/z{i}.bin"), &chunk);
            }
        });
        assert!(bomb.len() < 2 * 1024 * 1024);
        assert!(err(inspect(&bomb)).contains("200 MiB"));
    }

    #[test]
    fn manifests_are_closed_and_checked() {
        let ok = manifest("com.example.tool", "1.0.0");
        assert!(Manifest::parse(ok.to_string().as_bytes()).is_ok());
        let mut extra = ok.clone();
        extra["surprise"] = json!(1);
        assert!(err(Manifest::parse(extra.to_string().as_bytes())).contains("surprise"));
        for bad_id in ["tool", "Com.example.tool", "com.example", "com..tool"] {
            let mut m = ok.clone();
            m["id"] = json!(bad_id);
            assert!(
                Manifest::parse(m.to_string().as_bytes()).is_err(),
                "{bad_id}"
            );
        }
        // Pages need the scope that lets them show.
        let mut m = ok.clone();
        m["scopes"] = json!([]);
        assert!(err(Manifest::parse(m.to_string().as_bytes())).contains("ui:contribute"));
        // The runtime block must be the one its type names.
        let mut m = ok.clone();
        m["runtime"] = json!({"type": "http", "ui": {}});
        assert!(Manifest::parse(m.to_string().as_bytes()).is_err());
    }

    #[test]
    fn version_ranges_are_written_with_spaces() {
        assert!(compatible(">=0.1.0 <0.3.0", "0.2.5").unwrap());
        assert!(!compatible(">=0.1.0 <0.3.0", "0.3.0").unwrap());
        assert!(compatible(">=0.1.0", "0.2.0-rc.1").unwrap());
        // A development build satisfies any range.
        assert!(compatible(">=9.0.0", "dev").unwrap());
        assert!(compatible("nonsense", "0.2.0").is_err());
    }

    #[test]
    fn a_signature_binds_id_version_and_hash() {
        let key = signing_key();
        let pk = PublicKey {
            id: "k1".into(),
            public_key: public_b64(&key),
        };
        let bytes = package(&manifest("com.example.tool", "1.0.0"));
        let hash = sha256_hex(&bytes);
        let rel = release(&key, "k1", "com.example.tool", "1.0.0", &bytes);
        let sig = rel["signature"]["value"].as_str().unwrap();
        sign::verify(&pk, "com.example.tool", "1.0.0", &hash, sig).unwrap();
        // Another version, another app, another file, another key: all refused.
        assert!(sign::verify(&pk, "com.example.tool", "1.0.1", &hash, sig).is_err());
        assert!(sign::verify(&pk, "com.example.other", "1.0.0", &hash, sig).is_err());
        assert!(
            sign::verify(&pk, "com.example.tool", "1.0.0", &sha256_hex(b"other"), sig).is_err()
        );
        let stranger = PublicKey {
            id: "k1".into(),
            public_key: public_b64(&signing_key()),
        };
        assert!(sign::verify(&stranger, "com.example.tool", "1.0.0", &hash, sig).is_err());
    }

    #[test]
    fn fingerprints_are_grouped_and_compared_loosely() {
        let pk = PublicKey {
            id: "k".into(),
            public_key: public_b64(&signing_key()),
        };
        let f = pk.fingerprint().unwrap();
        assert_eq!(f.split(' ').count(), 16);
        assert_eq!(
            sign::normalize_fingerprint(&f.to_uppercase()),
            sign::normalize_fingerprint(&f)
        );
    }
}
