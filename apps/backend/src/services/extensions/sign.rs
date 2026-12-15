//! Signatures: Ed25519 over a fixed statement (work-extension-sdk, docs/signing.md).

use base64::{engine::general_purpose::STANDARD, Engine};
use ed25519_dalek::{Signature, VerifyingKey};
use sha2::{Digest, Sha256};

use super::{invalid, ExtError};

/// A repository's public key, as pinned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicKey {
    pub id: String,
    /// The raw 32 bytes, base64.
    pub public_key: String,
}

impl PublicKey {
    fn verifying(&self) -> Result<VerifyingKey, ExtError> {
        let raw = STANDARD
            .decode(&self.public_key)
            .map_err(|_| invalid(format!("key {} is not base64", self.id)))?;
        let raw: [u8; 32] = raw
            .try_into()
            .map_err(|_| invalid(format!("key {} is not 32 bytes", self.id)))?;
        VerifyingKey::from_bytes(&raw)
            .map_err(|_| invalid(format!("key {} is not a valid key", self.id)))
    }

    /// SHA-256 of the raw key bytes, hex, in groups of four, for people to compare.
    pub fn fingerprint(&self) -> Result<String, ExtError> {
        let raw = STANDARD
            .decode(&self.public_key)
            .map_err(|_| invalid(format!("key {} is not base64", self.id)))?;
        Ok(group(&hex::encode(Sha256::digest(raw))))
    }
}

fn group(hex: &str) -> String {
    hex.as_bytes()
        .chunks(4)
        .map(|c| std::str::from_utf8(c).unwrap_or(""))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Fingerprints are compared without spaces and in lower case.
pub fn normalize_fingerprint(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_lowercase()
}

/// The bytes that are signed. Changing this breaks every signature ever made.
pub fn statement(id: &str, version: &str, sha256_hex: &str) -> Vec<u8> {
    format!("work-ext-v1\n{id}\n{version}\n{sha256_hex}\n").into_bytes()
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// Does `signature_b64` sign the statement for this package with `key`? Uses the strict check, which
/// refuses malleable signatures and weak keys.
pub fn verify(
    key: &PublicKey,
    id: &str,
    version: &str,
    sha256_hex: &str,
    signature_b64: &str,
) -> Result<(), ExtError> {
    let raw = STANDARD
        .decode(signature_b64)
        .map_err(|_| ExtError::Untrusted("the signature is not base64".into()))?;
    let raw: [u8; 64] = raw
        .try_into()
        .map_err(|_| ExtError::Untrusted("the signature has the wrong length".into()))?;
    key.verifying()?
        .verify_strict(
            &statement(id, version, sha256_hex),
            &Signature::from_bytes(&raw),
        )
        .map_err(|_| ExtError::Untrusted("the signature does not match the package".into()))
}
