//! Where uploaded files live: the local disk, an S3-compatible bucket or an Azure Blob container.
//! Objects are always named by a server-generated UUID, never by anything the client sent, and the
//! bucket or container is private: files are only ever served through the authenticated API.
//!
//! With `WORK_ENCRYPTION_KEY` set, every file is stored encrypted (AES-256-GCM, a key derived from
//! that one for files only). The disk, bucket or container then only ever holds ciphertext:
//! `WORKENC1`, the key's id (8 bytes), a random nonce (12 bytes), then the sealed bytes, bound to
//! the object's name so files cannot be swapped. Files stored before (or without the key) stay
//! readable as they are; `work-backend encrypt-files` encrypts them in place.

use std::sync::Arc;

use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm, Nonce,
};
use bytes::Bytes;
use futures_util::StreamExt;
use object_store::{
    aws::AmazonS3Builder, azure::MicrosoftAzureBuilder, local::LocalFileSystem, path::Path,
    ObjectStore, ObjectStoreExt, PutMode, PutOptions, PutPayload,
};
use uuid::Uuid;

use crate::{
    config::{Config, StorageConfig},
    error::ApiError,
};

const MAGIC: &[u8; 8] = b"WORKENC1";
const HEADER: usize = 8 + 8 + 12;

/// The key files are encrypted with, and its id (so a wrong key is told apart from damage).
#[derive(Clone)]
struct FileKey {
    cipher: Aes256Gcm,
    id: [u8; 8],
}

impl FileKey {
    /// Derived from `WORK_ENCRYPTION_KEY`, for files only: the other uses of that key never share it.
    fn derive(master: &[u8; 32]) -> Self {
        use sha2::{Digest, Sha256};
        let key: [u8; 32] = Sha256::new()
            .chain_update(b"work file encryption v1\0")
            .chain_update(master)
            .finalize()
            .into();
        let id: [u8; 8] = Sha256::digest(key)[..8].try_into().expect("8 bytes");
        Self {
            cipher: Aes256Gcm::new(&key.into()),
            id,
        }
    }

    fn aad(&self, object: Uuid) -> [u8; 32] {
        let mut aad = [0u8; 32];
        aad[..8].copy_from_slice(MAGIC);
        aad[8..16].copy_from_slice(&self.id);
        aad[16..].copy_from_slice(object.as_bytes());
        aad
    }

    fn seal(&self, object: Uuid, plain: &[u8]) -> Vec<u8> {
        let mut nonce = [0u8; 12];
        crate::security::auth::os_random(&mut nonce);
        let sealed = self
            .cipher
            .encrypt(
                &Nonce::from(nonce),
                Payload {
                    msg: plain,
                    aad: &self.aad(object),
                },
            )
            .expect("AES-GCM encryption cannot fail for in-memory buffers");
        let mut out = Vec::with_capacity(HEADER + sealed.len());
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&self.id);
        out.extend_from_slice(&nonce);
        out.extend(sealed);
        out
    }

    fn open(&self, object: Uuid, stored: &[u8]) -> Result<Vec<u8>, String> {
        if stored.len() < HEADER + 16 {
            return Err("encrypted file is cut short".into());
        }
        if stored[8..16] != self.id {
            return Err("file was encrypted with another WORK_ENCRYPTION_KEY".into());
        }
        let nonce: [u8; 12] = stored[16..HEADER].try_into().expect("12 bytes");
        self.cipher
            .decrypt(
                &Nonce::from(nonce),
                Payload {
                    msg: &stored[HEADER..],
                    aad: &self.aad(object),
                },
            )
            .map_err(|_| "encrypted file is damaged or not this object".into())
    }
}

fn is_sealed(stored: &[u8]) -> bool {
    stored.starts_with(MAGIC)
}

#[derive(Clone)]
pub struct Storage {
    store: Arc<dyn ObjectStore>,
    key: Option<FileKey>,
}

/// A file that cannot be read back: logged with the reason, answered as an internal error.
fn unreadable(key: Uuid, why: String) -> ApiError {
    tracing::error!(%key, "stored file cannot be read: {why}");
    ApiError::Internal(why.into())
}

fn internal(e: impl std::error::Error + Send + Sync + 'static) -> ApiError {
    ApiError::Internal(Box::new(e))
}

impl Storage {
    pub fn from_config(config: &Config) -> Result<Self, String> {
        let store: Arc<dyn ObjectStore> = match &config.storage {
            StorageConfig::Local => {
                std::fs::create_dir_all(&config.upload_dir)
                    .map_err(|e| format!("upload directory {}: {e}", config.upload_dir))?;
                Arc::new(
                    LocalFileSystem::new_with_prefix(&config.upload_dir)
                        .map_err(|e| e.to_string())?,
                )
            }
            StorageConfig::S3(s3) => {
                let mut b = AmazonS3Builder::new()
                    .with_bucket_name(&s3.bucket)
                    .with_region(&s3.region)
                    .with_allow_http(s3.allow_http);
                if let Some(endpoint) = &s3.endpoint {
                    // Custom endpoints (MinIO, R2, ...) use path-style addressing.
                    b = b
                        .with_endpoint(endpoint)
                        .with_virtual_hosted_style_request(false);
                }
                // Without keys the instance role / web identity of the environment is used.
                if let (Some(id), Some(secret)) = (&s3.access_key_id, &s3.secret_access_key) {
                    b = b.with_access_key_id(id).with_secret_access_key(secret);
                }
                Arc::new(b.build().map_err(|e| e.to_string())?)
            }
            StorageConfig::Azure(az) => {
                let mut b = MicrosoftAzureBuilder::new()
                    .with_account(&az.account)
                    .with_container_name(&az.container)
                    .with_allow_http(az.allow_http);
                if let Some(endpoint) = &az.endpoint {
                    b = b.with_endpoint(endpoint.clone());
                }
                // Without a key, a managed identity of the environment is used.
                if let Some(key) = &az.access_key {
                    b = b.with_access_key(key);
                }
                Arc::new(b.build().map_err(|e| e.to_string())?)
            }
        };
        Ok(Self::new(store, config.encryption_key.as_ref()))
    }

    fn new(store: Arc<dyn ObjectStore>, master: Option<&[u8; 32]>) -> Self {
        Self {
            store,
            key: master.map(FileKey::derive),
        }
    }

    /// Files are encrypted at rest (`WORK_ENCRYPTION_KEY` is set).
    pub fn encrypted(&self) -> bool {
        self.key.is_some()
    }

    /// What is written for `bytes`: sealed when there is a key.
    fn stored(&self, key: Uuid, bytes: Bytes) -> Bytes {
        match &self.key {
            Some(k) => Bytes::from(k.seal(key, &bytes)),
            None => bytes,
        }
    }

    fn path(key: Uuid) -> Path {
        Path::from(key.to_string())
    }

    /// Fails if the object exists: a key is written exactly once.
    pub async fn put(&self, key: Uuid, bytes: Bytes) -> Result<(), ApiError> {
        self.store
            .put_opts(
                &Self::path(key),
                PutPayload::from_bytes(self.stored(key, bytes)),
                PutOptions {
                    mode: PutMode::Create,
                    ..Default::default()
                },
            )
            .await
            .map(|_| ())
            .map_err(internal)
    }

    /// Writes a file back from a backup; an existing copy is replaced by the same bytes.
    pub async fn restore(&self, key: Uuid, bytes: Bytes) -> Result<(), ApiError> {
        self.store
            .put(
                &Self::path(key),
                PutPayload::from_bytes(self.stored(key, bytes)),
            )
            .await
            .map(|_| ())
            .map_err(internal)
    }

    async fn raw(&self, key: Uuid) -> Result<Bytes, ApiError> {
        match self.store.get(&Self::path(key)).await {
            Ok(r) => r.bytes().await.map_err(internal),
            Err(object_store::Error::NotFound { .. }) => Err(ApiError::NotFound),
            Err(e) => Err(internal(e)),
        }
    }

    /// The file's bytes, decrypted. Files stored unencrypted are returned as they are.
    pub async fn get(&self, key: Uuid) -> Result<Bytes, ApiError> {
        let stored = self.raw(key).await?;
        if !is_sealed(&stored) {
            return Ok(stored);
        }
        match &self.key {
            Some(k) => k
                .open(key, &stored)
                .map(Bytes::from)
                .map_err(|why| unreadable(key, why)),
            None => Err(unreadable(
                key,
                "file is encrypted but WORK_ENCRYPTION_KEY is not set".into(),
            )),
        }
    }

    /// Encrypts every file still stored unencrypted, in place. Returns (encrypted, already were).
    pub async fn encrypt_all(&self) -> Result<(usize, usize), String> {
        let Some(k) = &self.key else {
            return Err("WORK_ENCRYPTION_KEY is not set".into());
        };
        let mut names = Vec::new();
        let mut list = self.store.list(None);
        while let Some(meta) = list.next().await {
            names.push(meta.map_err(|e| e.to_string())?.location);
        }
        let (mut done, mut already) = (0, 0);
        for name in names {
            // Only the files this server wrote: named by a UUID.
            let Ok(key) = Uuid::parse_str(name.as_ref()) else {
                continue;
            };
            let stored = self.raw(key).await.map_err(|e| format!("{key}: {e:?}"))?;
            if is_sealed(&stored) {
                already += 1;
                continue;
            }
            self.store
                .put(&name, PutPayload::from(k.seal(key, &stored)))
                .await
                .map_err(|e| format!("{key}: {e}"))?;
            done += 1;
        }
        Ok((done, already))
    }

    /// Removes stored files after the rows that pointed to them are gone (a deleted project or
    /// account), in the background: the request does not wait, and a failure is only logged.
    pub fn delete_later(&self, keys: Vec<String>) {
        let store = self.clone();
        tokio::spawn(async move {
            for key in keys.iter().filter_map(|k| Uuid::parse_str(k).ok()) {
                store.delete(key).await;
            }
        });
    }

    pub async fn delete(&self, key: Uuid) {
        if let Err(e) = self.store.delete(&Self::path(key)).await {
            tracing::warn!(error = %e, %key, "deleting a stored file failed");
        }
    }
}

#[cfg(test)]
mod tests {
    use object_store::memory::InMemory;

    use super::*;

    fn stores() -> (Arc<InMemory>, Storage, Storage) {
        let mem = Arc::new(InMemory::new());
        let plain = Storage::new(mem.clone(), None);
        let sealed = Storage::new(mem.clone(), Some(&[7u8; 32]));
        (mem, plain, sealed)
    }

    async fn on_disk(mem: &InMemory, key: Uuid) -> Bytes {
        mem.get(&Storage::path(key))
            .await
            .unwrap()
            .bytes()
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn files_are_stored_encrypted_and_read_back() {
        let (mem, _, s) = stores();
        let key = Uuid::new_v4();
        s.put(key, Bytes::from_static(b"secret notes"))
            .await
            .unwrap();
        let raw = on_disk(&mem, key).await;
        assert!(raw.starts_with(MAGIC));
        assert!(
            !raw.windows(6).any(|w| w == b"secret"),
            "no plaintext at rest"
        );
        assert_eq!(
            s.get(key).await.unwrap(),
            Bytes::from_static(b"secret notes")
        );
        // The same content twice is stored differently (random nonces).
        let other = Uuid::new_v4();
        s.put(other, Bytes::from_static(b"secret notes"))
            .await
            .unwrap();
        assert_ne!(on_disk(&mem, other).await[HEADER..], raw[HEADER..]);
    }

    #[tokio::test]
    async fn swapped_damaged_or_foreign_files_are_refused() {
        let (mem, plain, s) = stores();
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        s.put(a, Bytes::from_static(b"a")).await.unwrap();
        // Another object's ciphertext under this name.
        let copied = on_disk(&mem, a).await;
        mem.put(&Storage::path(b), PutPayload::from_bytes(copied.clone()))
            .await
            .unwrap();
        assert!(s.get(b).await.is_err());
        // One bit flipped.
        let mut bad = copied.to_vec();
        *bad.last_mut().unwrap() ^= 1;
        mem.put(&Storage::path(a), PutPayload::from(bad))
            .await
            .unwrap();
        assert!(s.get(a).await.is_err());
        // Another key, or none at all.
        let c = Uuid::new_v4();
        s.put(c, Bytes::from_static(b"c")).await.unwrap();
        let foreign = Storage::new(mem.clone(), Some(&[8u8; 32]));
        assert!(foreign.get(c).await.is_err());
        assert!(plain.get(c).await.is_err());
    }

    #[tokio::test]
    async fn old_plain_files_stay_readable_and_are_encrypted_in_place() {
        let (mem, plain, s) = stores();
        let old = Uuid::new_v4();
        plain
            .put(old, Bytes::from_static(b"from before"))
            .await
            .unwrap();
        assert_eq!(
            s.get(old).await.unwrap(),
            Bytes::from_static(b"from before")
        );
        let new = Uuid::new_v4();
        s.put(new, Bytes::from_static(b"new")).await.unwrap();
        // Something else in the store is left alone.
        mem.put(&Path::from("readme.txt"), PutPayload::from_static(b"x"))
            .await
            .unwrap();

        assert_eq!(s.encrypt_all().await.unwrap(), (1, 1));
        assert!(on_disk(&mem, old).await.starts_with(MAGIC));
        assert_eq!(
            s.get(old).await.unwrap(),
            Bytes::from_static(b"from before")
        );
        assert_eq!(s.encrypt_all().await.unwrap(), (0, 2));
        assert!(plain.encrypt_all().await.is_err());
    }
}
