use serde::Serialize;
use serde_json::Value;
use sqlx::{Row, SqlitePool};

#[derive(Debug, thiserror::Error)]
pub enum EdgeRepoError {
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

/// One edge as seen from a focus node, with the neighbour's title for display.
#[derive(Debug, Clone, Serialize)]
pub struct EdgeView {
    pub id: String,
    pub edge_type: String,
    /// The node on the other end of the edge from the focus node.
    pub neighbour_id: String,
    pub neighbour_title: String,
    pub metadata: Value,
    pub created_at: String,
}

/// The Links View payload: every relationship touching one node, split by direction.
#[derive(Debug, Clone, Serialize)]
pub struct LinksView {
    pub node_id: String,
    /// Edges where this node is the source (`node -[type]-> neighbour`).
    pub outgoing: Vec<EdgeView>,
    /// Edges where this node is the target (`neighbour -[type]-> node`).
    pub incoming: Vec<EdgeView>,
}

#[derive(Debug, Clone)]
pub struct EdgeRepository {
    pool: SqlitePool,
}

impl EdgeRepository {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn links_for_node(&self, node_id: &str) -> Result<LinksView, EdgeRepoError> {
        let outgoing_rows = sqlx::query(
            r#"
            SELECT e.id, e.edge_type, e.to_node_id AS neighbour_id,
                   COALESCE(n.title, '(missing)') AS neighbour_title,
                   e.metadata, e.created_at
            FROM edges e
            LEFT JOIN nodes n ON n.id = e.to_node_id
            WHERE e.from_node_id = ?
            ORDER BY e.edge_type, e.created_at
            "#,
        )
        .bind(node_id)
        .fetch_all(&self.pool)
        .await?;

        let incoming_rows = sqlx::query(
            r#"
            SELECT e.id, e.edge_type, e.from_node_id AS neighbour_id,
                   COALESCE(n.title, '(missing)') AS neighbour_title,
                   e.metadata, e.created_at
            FROM edges e
            LEFT JOIN nodes n ON n.id = e.from_node_id
            WHERE e.to_node_id = ?
            ORDER BY e.edge_type, e.created_at
            "#,
        )
        .bind(node_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(LinksView {
            node_id: node_id.to_string(),
            outgoing: outgoing_rows.into_iter().map(row_to_edge_view).collect(),
            incoming: incoming_rows.into_iter().map(row_to_edge_view).collect(),
        })
    }
}

fn row_to_edge_view(row: sqlx::sqlite::SqliteRow) -> EdgeView {
    let metadata_raw: String = row.get("metadata");
    EdgeView {
        id: row.get("id"),
        edge_type: row.get("edge_type"),
        neighbour_id: row.get("neighbour_id"),
        neighbour_title: row.get("neighbour_title"),
        metadata: serde_json::from_str(&metadata_raw).unwrap_or(Value::Null),
        created_at: row.get("created_at"),
    }
}
