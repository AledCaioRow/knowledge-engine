use crate::model::blob::{ContentHash, StoredBlob};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};
use ulid::Ulid;

#[derive(Debug, thiserror::Error)]
pub enum BlobStoreError {
    #[error("invalid SHA-256 content hash: {0}")]
    InvalidContentHash(String),

    #[error("I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
}

#[derive(Debug, Clone)]
pub struct LocalBlobStore {
    root: PathBuf,
}

impl LocalBlobStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn put_bytes(&self, bytes: &[u8]) -> Result<StoredBlob, BlobStoreError> {
        let content_hash = hash_bytes(bytes);
        let final_path = self.path_for_hash(&content_hash)?;

        if !final_path.exists() {
            let parent = final_path.parent().expect("blob path should have parent");
            fs::create_dir_all(parent).map_err(|source| BlobStoreError::Io {
                path: parent.to_path_buf(),
                source,
            })?;

            let temp_path = parent.join(format!(".{}.tmp", Ulid::new()));
            fs::write(&temp_path, bytes).map_err(|source| BlobStoreError::Io {
                path: temp_path.clone(),
                source,
            })?;

            fs::rename(&temp_path, &final_path).map_err(|source| BlobStoreError::Io {
                path: final_path.clone(),
                source,
            })?;
        }

        Ok(StoredBlob {
            content_hash,
            byte_size: bytes.len() as u64,
            stored_path: final_path.to_string_lossy().to_string(),
        })
    }

    pub fn get_bytes(&self, content_hash: &str) -> Result<Vec<u8>, BlobStoreError> {
        let path = self.path_for_hash(content_hash)?;
        fs::read(&path).map_err(|source| BlobStoreError::Io { path, source })
    }

    pub fn exists(&self, content_hash: &str) -> Result<bool, BlobStoreError> {
        let path = self.path_for_hash(content_hash)?;
        Ok(path.exists())
    }

    pub fn path_for_hash(&self, content_hash: &str) -> Result<PathBuf, BlobStoreError> {
        Ok(self.root.join(shard_relative_path(content_hash)?))
    }
}

pub fn hash_bytes(bytes: &[u8]) -> ContentHash {
    let digest = Sha256::digest(bytes);
    hex::encode(digest)
}

pub fn shard_relative_path(content_hash: &str) -> Result<PathBuf, BlobStoreError> {
    validate_sha256_hash(content_hash)?;

    Ok(PathBuf::from(&content_hash[0..2])
        .join(&content_hash[2..4])
        .join(content_hash))
}

fn validate_sha256_hash(content_hash: &str) -> Result<(), BlobStoreError> {
    let is_valid =
        content_hash.len() == 64 && content_hash.chars().all(|char| char.is_ascii_hexdigit());

    if is_valid {
        Ok(())
    } else {
        Err(BlobStoreError::InvalidContentHash(content_hash.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_blob_dir() -> PathBuf {
        std::env::temp_dir().join(format!("knowledge-engine-blob-test-{}", Ulid::new()))
    }

    #[test]
    fn hash_bytes_returns_sha256_hex() {
        let hash = hash_bytes(b"hello file system");

        assert_eq!(hash.len(), 64);
        assert!(hash.chars().all(|char| char.is_ascii_hexdigit()));
    }

    #[test]
    fn shard_relative_path_uses_first_four_hash_chars() {
        let hash = "abcdef1234567890abcdef1234567890abcdef1234567890abcdef1234567890";
        let path = shard_relative_path(hash).unwrap();

        assert_eq!(path, PathBuf::from("ab").join("cd").join(hash));
    }

    #[test]
    fn shard_relative_path_rejects_invalid_hash() {
        let result = shard_relative_path("not-a-real-hash");
        assert!(result.is_err());
    }

    #[test]
    fn put_bytes_stores_and_get_bytes_retrieves_content() {
        let root = temp_blob_dir();
        let store = LocalBlobStore::new(&root);

        let stored = store.put_bytes(b"hello knowledge engine").unwrap();
        let retrieved = store.get_bytes(&stored.content_hash).unwrap();

        assert_eq!(retrieved, b"hello knowledge engine");
        assert!(PathBuf::from(stored.stored_path).exists());

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn put_bytes_dedupes_identical_content() {
        let root = temp_blob_dir();
        let store = LocalBlobStore::new(&root);

        let first = store.put_bytes(b"same content").unwrap();
        let second = store.put_bytes(b"same content").unwrap();

        assert_eq!(first.content_hash, second.content_hash);
        assert_eq!(first.stored_path, second.stored_path);

        let _ = fs::remove_dir_all(root);
    }
}
