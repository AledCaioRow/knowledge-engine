use crate::storage::blob_store::LocalBlobStore;
use sqlx::SqlitePool;

#[derive(Debug, Clone)]
pub struct AppState {
    pub db_pool: SqlitePool,
    pub blob_store: LocalBlobStore,
}
