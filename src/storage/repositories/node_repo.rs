use crate::model::node::{ExtractionStatus, NewNode, Node, NodeKind, SourceType};
use serde_json::Value;
use sqlx::{Row, SqlitePool};

#[derive(Debug, thiserror::Error)]
pub enum NodeRepoError {
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),

    #[error("invalid node_kind from database: {0}")]
    InvalidNodeKind(String),

    #[error("invalid source_type from database: {0}")]
    InvalidSourceType(String),

    #[error("invalid extraction_status from database: {0}")]
    InvalidExtractionStatus(String),

    #[error("invalid JSON in {field} for node {node_id}: {source}")]
    InvalidJson {
        node_id: String,
        field: String,
        #[source]
        source: serde_json::Error,
    },
}

#[derive(Debug, Clone)]
pub struct NodeRepository {
    pool: SqlitePool,
}

impl NodeRepository {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn insert_node(&self, new_node: &NewNode) -> Result<Node, NodeRepoError> {
        let schema_overlay = serde_json::to_string(&new_node.schema_overlay)
            .expect("schema_overlay Value should serialize");
        let metadata =
            serde_json::to_string(&new_node.metadata).expect("metadata Value should serialize");

        sqlx::query(
            r#"
            INSERT INTO nodes (
              id,
              node_kind,
              definition_id,
              definition_version,
              source_type,
              title,
              content_hash,
              uri,
              connector,
              mime,
              schema_overlay,
              metadata,
              extraction_status,
              extraction_strategy,
              extracted_text,
              extraction_error,
              retry_count,
              last_retried_at,
              extracted_at,
              extract_signature,
              created_at,
              updated_at,
              last_synced_at
            )
            VALUES (
              ?,
              ?,
              ?,
              ?,
              ?,
              ?,
              ?,
              ?,
              ?,
              ?,
              ?,
              ?,
              ?,
              ?,
              ?,
              ?,
              ?,
              ?,
              ?,
              ?,
              datetime('now'),
              datetime('now'),
              NULL
            )
            "#,
        )
        .bind(&new_node.id)
        .bind(new_node.node_kind.as_str())
        .bind(&new_node.definition_id)
        .bind(new_node.definition_version)
        .bind(new_node.source_type.as_str())
        .bind(&new_node.title)
        .bind(&new_node.content_hash)
        .bind(&new_node.uri)
        .bind(&new_node.connector)
        .bind(&new_node.mime)
        .bind(schema_overlay)
        .bind(metadata)
        .bind(new_node.extraction_status.as_str())
        .bind(&new_node.extraction_strategy)
        .bind(&new_node.extracted_text)
        .bind(&new_node.extraction_error)
        .bind(new_node.retry_count)
        .bind(&new_node.last_retried_at)
        .bind(&new_node.extracted_at)
        .bind(&new_node.extract_signature)
        .execute(&self.pool)
        .await?;

        self.get_node(&new_node.id)
            .await?
            .ok_or_else(|| sqlx::Error::RowNotFound.into())
    }

    pub async fn get_node(&self, id: &str) -> Result<Option<Node>, NodeRepoError> {
        let row = sqlx::query(
            r#"
            SELECT
              id,
              node_kind,
              definition_id,
              definition_version,
              source_type,
              title,
              content_hash,
              uri,
              connector,
              mime,
              schema_overlay,
              metadata,
              extraction_status,
              extraction_strategy,
              extracted_text,
              extraction_error,
              retry_count,
              last_retried_at,
              extracted_at,
              extract_signature,
              created_at,
              updated_at,
              last_synced_at
            FROM nodes
            WHERE id = ?
            "#,
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;

        row.map(row_to_node).transpose()
    }

    /// List nodes most-recently-created first. `limit` is capped by the caller.
    pub async fn list_nodes(&self, limit: i64, offset: i64) -> Result<Vec<Node>, NodeRepoError> {
        let rows = sqlx::query(
            r#"
            SELECT
              id,
              node_kind,
              definition_id,
              definition_version,
              source_type,
              title,
              content_hash,
              uri,
              connector,
              mime,
              schema_overlay,
              metadata,
              extraction_status,
              extraction_strategy,
              extracted_text,
              extraction_error,
              retry_count,
              last_retried_at,
              extracted_at,
              extract_signature,
              created_at,
              updated_at,
              last_synced_at
            FROM nodes
            ORDER BY created_at DESC, id DESC
            LIMIT ? OFFSET ?
            "#,
        )
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await?;

        rows.into_iter().map(row_to_node).collect()
    }

    /// List nodes reachable through one computed route: a (dimension, value) facet.
    /// This is the query behind faceted navigation — "format -> pdf", "topic -> retrieval".
    pub async fn list_nodes_by_facet(
        &self,
        dimension: &str,
        value: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<Node>, NodeRepoError> {
        let rows = sqlx::query(
            r#"
            SELECT
              n.id,
              n.node_kind,
              n.definition_id,
              n.definition_version,
              n.source_type,
              n.title,
              n.content_hash,
              n.uri,
              n.connector,
              n.mime,
              n.schema_overlay,
              n.metadata,
              n.extraction_status,
              n.extraction_strategy,
              n.extracted_text,
              n.extraction_error,
              n.retry_count,
              n.last_retried_at,
              n.extracted_at,
              n.extract_signature,
              n.created_at,
              n.updated_at,
              n.last_synced_at
            FROM nodes n
            JOIN node_facets nf ON nf.node_id = n.id
            JOIN facets f ON f.id = nf.facet_id
            WHERE f.dimension = ? AND f.value = ?
            ORDER BY n.created_at DESC, n.id DESC
            LIMIT ? OFFSET ?
            "#,
        )
        .bind(dimension)
        .bind(value)
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await?;

        rows.into_iter().map(row_to_node).collect()
    }

    pub async fn count_nodes(&self) -> Result<i64, NodeRepoError> {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM nodes")
            .fetch_one(&self.pool)
            .await?;
        Ok(count)
    }
}

fn row_to_node(row: sqlx::sqlite::SqliteRow) -> Result<Node, NodeRepoError> {
    let id: String = row.get("id");
    let schema_overlay_raw: String = row.get("schema_overlay");
    let metadata_raw: String = row.get("metadata");

    let schema_overlay = serde_json::from_str::<Value>(&schema_overlay_raw).map_err(|source| {
        NodeRepoError::InvalidJson {
            node_id: id.clone(),
            field: "schema_overlay".to_string(),
            source,
        }
    })?;

    let metadata = serde_json::from_str::<Value>(&metadata_raw).map_err(|source| {
        NodeRepoError::InvalidJson {
            node_id: id.clone(),
            field: "metadata".to_string(),
            source,
        }
    })?;

    Ok(Node {
        id,
        node_kind: parse_node_kind(row.get("node_kind"))?,
        definition_id: row.get("definition_id"),
        definition_version: row.get("definition_version"),
        source_type: parse_source_type(row.get("source_type"))?,
        title: row.get("title"),
        content_hash: row.get("content_hash"),
        uri: row.get("uri"),
        connector: row.get("connector"),
        mime: row.get("mime"),
        schema_overlay,
        metadata,
        extraction_status: parse_extraction_status(row.get("extraction_status"))?,
        extraction_strategy: row.get("extraction_strategy"),
        extracted_text: row.get("extracted_text"),
        extraction_error: row.get("extraction_error"),
        retry_count: row.get("retry_count"),
        last_retried_at: row.get("last_retried_at"),
        extracted_at: row.get("extracted_at"),
        extract_signature: row.get("extract_signature"),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
        last_synced_at: row.get("last_synced_at"),
    })
}

fn parse_node_kind(value: String) -> Result<NodeKind, NodeRepoError> {
    match value.as_str() {
        "file" => Ok(NodeKind::File),
        "fragment" => Ok(NodeKind::Fragment),
        "concept" => Ok(NodeKind::Concept),
        "external_ref" => Ok(NodeKind::ExternalRef),
        "api_object" => Ok(NodeKind::ApiObject),
        _ => Err(NodeRepoError::InvalidNodeKind(value)),
    }
}

fn parse_source_type(value: String) -> Result<SourceType, NodeRepoError> {
    match value.as_str() {
        "local" => Ok(SourceType::Local),
        "downloaded" => Ok(SourceType::Downloaded),
        "external_ref" => Ok(SourceType::ExternalRef),
        "api_synced" => Ok(SourceType::ApiSynced),
        "concept" => Ok(SourceType::Concept),
        _ => Err(NodeRepoError::InvalidSourceType(value)),
    }
}

fn parse_extraction_status(value: String) -> Result<ExtractionStatus, NodeRepoError> {
    match value.as_str() {
        "not_applicable" => Ok(ExtractionStatus::NotApplicable),
        "pending" => Ok(ExtractionStatus::Pending),
        "completed" => Ok(ExtractionStatus::Completed),
        "partial" => Ok(ExtractionStatus::Partial),
        "unsupported" => Ok(ExtractionStatus::Unsupported),
        "failed" => Ok(ExtractionStatus::Failed),
        _ => Err(NodeRepoError::InvalidExtractionStatus(value)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use sqlx::SqlitePool;

    async fn test_pool() -> SqlitePool {
        let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();

        sqlx::query(
            r#"
            CREATE TABLE definitions (
              id TEXT NOT NULL,
              version INTEGER NOT NULL,
              name TEXT NOT NULL,
              PRIMARY KEY (id, version)
            );

            CREATE TABLE blobs (
              content_hash TEXT PRIMARY KEY,
              byte_size INTEGER NOT NULL,
              stored_path TEXT NOT NULL,
              ingested_at TEXT NOT NULL
            );

            CREATE TABLE nodes (
              id TEXT PRIMARY KEY,
              node_kind TEXT NOT NULL,
              definition_id TEXT NOT NULL,
              definition_version INTEGER NOT NULL,
              source_type TEXT NOT NULL,
              title TEXT NOT NULL,
              content_hash TEXT,
              uri TEXT,
              connector TEXT,
              mime TEXT,
              schema_overlay TEXT NOT NULL DEFAULT '{}',
              metadata TEXT NOT NULL DEFAULT '{}',
              extraction_status TEXT NOT NULL,
              extraction_strategy TEXT,
              extracted_text TEXT,
              extraction_error TEXT,
              retry_count INTEGER NOT NULL DEFAULT 0,
              last_retried_at TEXT,
              extracted_at TEXT,
              extract_signature TEXT,
              created_at TEXT NOT NULL,
              updated_at TEXT NOT NULL,
              last_synced_at TEXT
            );
            "#,
        )
        .execute(&pool)
        .await
        .unwrap();

        sqlx::query(
            "INSERT INTO definitions (id, version, name) VALUES ('plain_text', 1, 'plain_text')",
        )
        .execute(&pool)
        .await
        .unwrap();

        pool
    }

    fn new_test_node(id: &str) -> NewNode {
        NewNode {
            id: id.to_string(),
            node_kind: NodeKind::File,
            definition_id: "plain_text".to_string(),
            definition_version: 1,
            source_type: SourceType::Local,
            title: "hello.txt".to_string(),
            content_hash: None,
            uri: None,
            connector: None,
            mime: Some("text/plain".to_string()),
            schema_overlay: json!({}),
            metadata: json!({
                "original_filename": "hello.txt",
                "byte_size": 12,
                "mime": "text/plain"
            }),
            extraction_status: ExtractionStatus::Completed,
            extraction_strategy: Some("plain_text".to_string()),
            extracted_text: Some("hello world".to_string()),
            extraction_error: None,
            retry_count: 0,
            last_retried_at: None,
            extracted_at: Some("2026-01-01T00:00:00Z".to_string()),
            extract_signature: None,
        }
    }

    #[tokio::test]
    async fn insert_and_get_node_round_trips_json_and_status() {
        let pool = test_pool().await;
        let repo = NodeRepository::new(pool);

        let inserted = repo.insert_node(&new_test_node("node_1")).await.unwrap();

        assert_eq!(inserted.id, "node_1");
        assert_eq!(inserted.node_kind, NodeKind::File);
        assert_eq!(inserted.source_type, SourceType::Local);
        assert_eq!(inserted.extraction_status, ExtractionStatus::Completed);
        assert_eq!(inserted.metadata["original_filename"], "hello.txt");

        let loaded = repo.get_node("node_1").await.unwrap().unwrap();

        assert_eq!(loaded.id, inserted.id);
        assert_eq!(loaded.extracted_text, Some("hello world".to_string()));
        assert_eq!(loaded.metadata["byte_size"], 12);
    }

    #[tokio::test]
    async fn get_node_returns_none_for_missing_node() {
        let pool = test_pool().await;
        let repo = NodeRepository::new(pool);

        let missing = repo.get_node("missing").await.unwrap();

        assert!(missing.is_none());
    }
}
