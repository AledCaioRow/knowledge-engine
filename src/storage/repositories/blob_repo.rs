use crate::model::blob::StoredBlob;
use sqlx::{Row, SqlitePool};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlobRecord {
    pub content_hash: String,
    pub byte_size: i64,
    pub mime: Option<String>,
    pub stored_path: String,
    pub ingested_at: String,
}

#[derive(Debug, thiserror::Error)]
pub enum BlobRepoError {
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

#[derive(Debug, Clone)]
pub struct BlobRepository {
    pool: SqlitePool,
}

impl BlobRepository {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn upsert_blob(
        &self,
        stored_blob: &StoredBlob,
        mime: Option<&str>,
    ) -> Result<BlobRecord, BlobRepoError> {
        sqlx::query(
            r#"
            INSERT OR IGNORE INTO blobs (
              content_hash,
              byte_size,
              mime,
              stored_path,
              ingested_at
            )
            VALUES (?, ?, ?, ?, datetime('now'))
            "#,
        )
        .bind(&stored_blob.content_hash)
        .bind(stored_blob.byte_size as i64)
        .bind(mime)
        .bind(&stored_blob.stored_path)
        .execute(&self.pool)
        .await?;

        self.get_blob(&stored_blob.content_hash)
            .await?
            .ok_or(sqlx::Error::RowNotFound.into())
    }

    pub async fn get_blob(&self, content_hash: &str) -> Result<Option<BlobRecord>, BlobRepoError> {
        let row = sqlx::query(
            r#"
            SELECT
              content_hash,
              byte_size,
              mime,
              stored_path,
              ingested_at
            FROM blobs
            WHERE content_hash = ?
            "#,
        )
        .bind(content_hash)
        .fetch_optional(&self.pool)
        .await?;

        Ok(row.map(row_to_blob_record))
    }
}

fn row_to_blob_record(row: sqlx::sqlite::SqliteRow) -> BlobRecord {
    BlobRecord {
        content_hash: row.get("content_hash"),
        byte_size: row.get("byte_size"),
        mime: row.get("mime"),
        stored_path: row.get("stored_path"),
        ingested_at: row.get("ingested_at"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::blob::StoredBlob;
    use sqlx::SqlitePool;

    async fn test_pool() -> SqlitePool {
        let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();

        sqlx::query(
            r#"
            CREATE TABLE blobs (
              content_hash TEXT PRIMARY KEY,
              byte_size INTEGER NOT NULL,
              mime TEXT,
              stored_path TEXT NOT NULL,
              ingested_at TEXT NOT NULL
            );
            "#,
        )
        .execute(&pool)
        .await
        .unwrap();

        pool
    }

    fn stored_blob() -> StoredBlob {
        StoredBlob {
            content_hash: "abcdef1234567890abcdef1234567890abcdef1234567890abcdef1234567890"
                .to_string(),
            byte_size: 123,
            stored_path: "data/blobs/ab/cd/abcdef".to_string(),
        }
    }

    #[tokio::test]
    async fn upsert_blob_inserts_and_gets_blob() {
        let pool = test_pool().await;
        let repo = BlobRepository::new(pool);

        let record = repo
            .upsert_blob(&stored_blob(), Some("text/plain"))
            .await
            .unwrap();

        assert_eq!(record.byte_size, 123);
        assert_eq!(record.mime, Some("text/plain".to_string()));

        let loaded = repo.get_blob(&record.content_hash).await.unwrap().unwrap();

        assert_eq!(loaded.content_hash, record.content_hash);
        assert_eq!(loaded.stored_path, "data/blobs/ab/cd/abcdef");
    }

    #[tokio::test]
    async fn upsert_blob_is_idempotent_for_same_hash() {
        let pool = test_pool().await;
        let repo = BlobRepository::new(pool);

        let first = repo
            .upsert_blob(&stored_blob(), Some("text/plain"))
            .await
            .unwrap();

        let second = repo
            .upsert_blob(&stored_blob(), Some("text/plain"))
            .await
            .unwrap();

        assert_eq!(first.content_hash, second.content_hash);

        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM blobs")
            .fetch_one(&repo.pool)
            .await
            .unwrap();

        assert_eq!(count, 1);
    }
}
