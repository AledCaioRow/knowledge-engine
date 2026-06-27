use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum NodeKind {
    File,
    Fragment,
    Concept,
    ExternalRef,
    ApiObject,
}

impl NodeKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Fragment => "fragment",
            Self::Concept => "concept",
            Self::ExternalRef => "external_ref",
            Self::ApiObject => "api_object",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SourceType {
    Local,
    Downloaded,
    ExternalRef,
    ApiSynced,
    Concept,
}

impl SourceType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Downloaded => "downloaded",
            Self::ExternalRef => "external_ref",
            Self::ApiSynced => "api_synced",
            Self::Concept => "concept",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExtractionStatus {
    NotApplicable,
    Pending,
    Completed,
    Partial,
    Unsupported,
    Failed,
}

impl ExtractionStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::NotApplicable => "not_applicable",
            Self::Pending => "pending",
            Self::Completed => "completed",
            Self::Partial => "partial",
            Self::Unsupported => "unsupported",
            Self::Failed => "failed",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Node {
    pub id: String,
    pub node_kind: NodeKind,
    pub definition_id: String,
    pub definition_version: i64,
    pub source_type: SourceType,
    pub title: String,
    pub content_hash: Option<String>,
    pub uri: Option<String>,
    pub connector: Option<String>,
    pub mime: Option<String>,
    pub schema_overlay: Value,
    pub metadata: Value,
    pub extraction_status: ExtractionStatus,
    pub extraction_strategy: Option<String>,
    pub extracted_text: Option<String>,
    pub extraction_error: Option<String>,
    pub retry_count: i64,
    pub last_retried_at: Option<String>,
    pub extracted_at: Option<String>,
    pub extract_signature: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub last_synced_at: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NewNode {
    pub id: String,
    pub node_kind: NodeKind,
    pub definition_id: String,
    pub definition_version: i64,
    pub source_type: SourceType,
    pub title: String,
    pub content_hash: Option<String>,
    pub uri: Option<String>,
    pub connector: Option<String>,
    pub mime: Option<String>,
    pub schema_overlay: Value,
    pub metadata: Value,
    pub extraction_status: ExtractionStatus,
    pub extraction_strategy: Option<String>,
    pub extracted_text: Option<String>,
    pub extraction_error: Option<String>,
    pub retry_count: i64,
    pub last_retried_at: Option<String>,
    pub extracted_at: Option<String>,
    pub extract_signature: Option<String>,
}
