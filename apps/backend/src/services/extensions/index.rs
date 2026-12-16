//! `repository.json` (work-extension-sdk, schemas/repository.schema.json, schema version 1).

use std::collections::BTreeSet;

use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use url::Url;

use super::{invalid, manifest::valid_id, sign::PublicKey, ExtError};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Maintainer {
    pub name: String,
    pub url: Option<String>,
    pub contact: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct IndexKey {
    pub id: String,
    pub alg: String,
    pub public_key: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Signature {
    pub key_id: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Release {
    pub version: String,
    pub channel: Option<String>,
    pub url: String,
    pub sha256: String,
    pub size: u64,
    pub signature: Signature,
    pub published: DateTime<Utc>,
    pub compatibility: Option<String>,
    pub scopes: Option<Vec<String>>,
    pub yanked: Option<bool>,
    pub changelog: Option<String>,
}

impl Release {
    pub fn is_stable(&self) -> bool {
        self.channel.as_deref().unwrap_or("stable") == "stable"
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Extension {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub icon: Option<String>,
    pub categories: Option<Vec<String>>,
    /// A longer description, as in the manifest's `listing.details`.
    pub details: Option<super::manifest::Text>,
    /// Pictures for the marketplace. Each names the hash of the file, so it cannot be swapped.
    pub screenshots: Option<Vec<Shot>>,
    pub homepage: Option<String>,
    pub support: Option<String>,
    pub privacy: Option<String>,
    pub releases: Vec<Release>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shot {
    pub url: String,
    pub sha256: String,
    pub alt: super::manifest::Text,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Revoked {
    pub sha256: String,
    pub id: Option<String>,
    pub version: Option<String>,
    pub reason: String,
    pub since: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Index {
    #[serde(rename = "$schema")]
    pub schema: Option<String>,
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub homepage: Option<String>,
    pub maintainer: Maintainer,
    pub updated: DateTime<Utc>,
    pub keys: Vec<IndexKey>,
    pub extensions: Vec<Extension>,
    pub revoked: Option<Vec<Revoked>>,
}

fn is_hex64(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn check_len(s: &str, max: usize, what: &str) -> Result<(), ExtError> {
    if s.is_empty() || s.chars().count() > max {
        return Err(invalid(format!("{what} must be 1 to {max} characters")));
    }
    Ok(())
}

impl Index {
    pub fn parse(bytes: &[u8]) -> Result<Self, ExtError> {
        let i: Index =
            serde_json::from_slice(bytes).map_err(|e| invalid(format!("repository.json: {e}")))?;
        i.validate()?;
        Ok(i)
    }

    pub fn keys(&self) -> Vec<PublicKey> {
        self.keys
            .iter()
            .map(|k| PublicKey {
                id: k.id.clone(),
                public_key: k.public_key.clone(),
            })
            .collect()
    }

    fn validate(&self) -> Result<(), ExtError> {
        if self.schema_version != 1 {
            return Err(invalid(format!(
                "schemaVersion {} is not supported",
                self.schema_version
            )));
        }
        let slug_ok = (3..=40).contains(&self.id.len())
            && self.id.starts_with(|c: char| c.is_ascii_lowercase())
            && self
                .id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if !slug_ok {
            return Err(invalid(
                "the repository id must be 3 to 40 characters: a-z, 0-9, -",
            ));
        }
        check_len(&self.name, 80, "name")?;
        check_len(&self.maintainer.name, 80, "maintainer.name")?;
        if self
            .description
            .as_deref()
            .is_some_and(|d| d.chars().count() > 500)
        {
            return Err(invalid("description is longer than 500 characters"));
        }
        if self.keys.is_empty() || self.keys.len() > 5 {
            return Err(invalid("a repository lists 1 to 5 keys"));
        }
        let mut key_ids = BTreeSet::new();
        for k in &self.keys {
            if k.alg != "ed25519" || !matches!(k.status.as_str(), "active" | "retired") {
                return Err(invalid(format!(
                    "key {} has an unsupported algorithm or status",
                    k.id
                )));
            }
            if !(3..=40).contains(&k.id.len()) || !key_ids.insert(&k.id) {
                return Err(invalid(format!("key id {} is invalid or repeated", k.id)));
            }
            let raw = STANDARD
                .decode(&k.public_key)
                .map_err(|_| invalid(format!("key {} is not base64", k.id)))?;
            if raw.len() != 32 {
                return Err(invalid(format!("key {} is not 32 bytes", k.id)));
            }
        }
        if self.extensions.len() > 500 {
            return Err(invalid("a repository lists at most 500 apps"));
        }
        let mut ext_ids = BTreeSet::new();
        for e in &self.extensions {
            if !valid_id(&e.id) || !ext_ids.insert(&e.id) {
                return Err(invalid(format!("app id {} is invalid or repeated", e.id)));
            }
            check_len(&e.name, 80, "an app's name")?;
            check_len(&e.summary, 200, "an app's summary")?;
            if let Some(d) = &e.details {
                d.check_up_to("an app's details", super::manifest::MAX_DETAILS)?;
            }
            let shots = e.screenshots.as_deref().unwrap_or_default();
            if shots.len() > super::manifest::MAX_SCREENSHOTS {
                return Err(invalid(format!("{} lists too many screenshots", e.id)));
            }
            for s in shots {
                if !is_hex64(&s.sha256) || s.url.len() > 2000 {
                    return Err(invalid(format!("{}: a screenshot is invalid", e.id)));
                }
                s.alt.check_up_to("a screenshot's alt text", 500)?;
            }
            for u in [&e.homepage, &e.support, &e.privacy].into_iter().flatten() {
                if !u.starts_with("https://") || u.len() > 2000 {
                    return Err(invalid(format!(
                        "{}: a link must be an https address",
                        e.id
                    )));
                }
            }
            if e.releases.is_empty() || e.releases.len() > 100 {
                return Err(invalid(format!("{} lists 1 to 100 releases", e.id)));
            }
            let mut versions = BTreeSet::new();
            for r in &e.releases {
                semver::Version::parse(&r.version).map_err(|_| {
                    invalid(format!("{}: {} is not a semantic version", e.id, r.version))
                })?;
                if !versions.insert(&r.version) {
                    return Err(invalid(format!("{} lists {} twice", e.id, r.version)));
                }
                if !is_hex64(&r.sha256) {
                    return Err(invalid(format!(
                        "{}@{}: sha256 is not 64 hex digits",
                        e.id, r.version
                    )));
                }
                if r.size == 0 || r.size as usize > super::MAX_PACKAGE_BYTES {
                    return Err(invalid(format!(
                        "{}@{}: the size is out of range",
                        e.id, r.version
                    )));
                }
                if !matches!(r.channel.as_deref(), None | Some("stable") | Some("beta")) {
                    return Err(invalid(format!("{}@{}: unknown channel", e.id, r.version)));
                }
                if !key_ids.contains(&r.signature.key_id) {
                    return Err(invalid(format!(
                        "{}@{} is signed with a key the index does not list",
                        e.id, r.version
                    )));
                }
                if STANDARD
                    .decode(&r.signature.value)
                    .map_or(true, |b| b.len() != 64)
                {
                    return Err(invalid(format!(
                        "{}@{}: the signature is not 64 bytes of base64",
                        e.id, r.version
                    )));
                }
                if r.url.len() > 2000 {
                    return Err(invalid("a package address is too long"));
                }
            }
        }
        let revoked = self.revoked.as_deref().unwrap_or_default();
        if revoked.len() > 1000
            || revoked
                .iter()
                .any(|r| !is_hex64(&r.sha256) || r.reason.chars().count() > 300)
        {
            return Err(invalid("the revoked list is invalid"));
        }
        Ok(())
    }

    /// An address from the index (a package, an icon), resolved against the index's own address.
    pub fn resolve(base: &Url, reference: &str) -> Result<Url, ExtError> {
        base.join(reference)
            .map_err(|_| invalid(format!("`{reference}` is not a valid address")))
    }

    pub fn find(&self, ext_id: &str) -> Option<&Extension> {
        self.extensions.iter().find(|e| e.id == ext_id)
    }
}

impl Extension {
    /// The release to offer: the one asked for, else the newest stable one. Yanked releases are never
    /// offered. `fits` says whether a release suits this instance.
    pub fn pick<'a>(
        &'a self,
        version: Option<&str>,
        fits: impl Fn(&Release) -> bool,
    ) -> Option<&'a Release> {
        let parse = |r: &Release| semver::Version::parse(&r.version).ok();
        match version {
            Some(v) => self
                .releases
                .iter()
                .find(|r| r.version == v && !r.yanked.unwrap_or(false) && fits(r)),
            None => self
                .releases
                .iter()
                .filter(|r| r.is_stable() && !r.yanked.unwrap_or(false) && fits(r))
                .max_by_key(|r| parse(r)),
        }
    }
}
