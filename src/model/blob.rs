use serde::{Deserialize, Serialize};

pub type ContentHash = String;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StoredBlob {
    pub content_hash: ContentHash,
    pub byte_size: u64,
    pub stored_path: String,
}
