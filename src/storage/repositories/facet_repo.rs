use crate::model::facet::{DimensionCardinality, Facet, FacetApplyMode, FacetAssignmentOutcome};
use serde::Serialize;
use sqlx::{Row, SqlitePool};

/// A facet dimension plus a live count of how many nodes are reachable through each of
/// its values. This is the data the keyboard-first Navigator renders as a route tree.
#[derive(Debug, Clone, Serialize)]
pub struct DimensionTree {
    pub name: String,
    pub description: String,
    pub cardinality: DimensionCardinality,
    pub facets: Vec<FacetCount>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FacetCount {
    pub id: String,
    pub dimension: String,
    pub value: String,
    pub node_count: i64,
}

#[derive(Debug, thiserror::Error)]
pub enum FacetRepoError {
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),

    #[error("facet not found: {0}")]
    FacetNotFound(String),

    #[error("invalid dimension cardinality from database: {0}")]
    InvalidDimensionCardinality(String),

    #[error(
        "facet dimension conflict: node already has {existing_facet_id} in dimension {dimension}; cannot add {new_facet_id} unless replace mode is explicit"
    )]
    FacetDimensionConflict {
        dimension: String,
        existing_facet_id: String,
        new_facet_id: String,
    },
}

#[derive(Debug, Clone)]
pub struct FacetRepository {
    pool: SqlitePool,
}

impl FacetRepository {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn get_facet(&self, facet_id: &str) -> Result<Option<Facet>, FacetRepoError> {
        let row = sqlx::query(
            r#"
            SELECT
              f.id,
              f.dimension,
              f.value,
              d.cardinality
            FROM facets f
            JOIN dimensions d ON d.name = f.dimension
            WHERE f.id = ?
            "#,
        )
        .bind(facet_id)
        .fetch_optional(&self.pool)
        .await?;

        row.map(row_to_facet).transpose()
    }

    pub async fn get_facet_by_dimension_value(
        &self,
        dimension: &str,
        value: &str,
    ) -> Result<Option<Facet>, FacetRepoError> {
        let row = sqlx::query(
            r#"
            SELECT
              f.id,
              f.dimension,
              f.value,
              d.cardinality
            FROM facets f
            JOIN dimensions d ON d.name = f.dimension
            WHERE f.dimension = ? AND f.value = ?
            "#,
        )
        .bind(dimension)
        .bind(value)
        .fetch_optional(&self.pool)
        .await?;

        row.map(row_to_facet).transpose()
    }

    pub async fn list_node_facets(&self, node_id: &str) -> Result<Vec<Facet>, FacetRepoError> {
        let rows = sqlx::query(
            r#"
            SELECT
              f.id,
              f.dimension,
              f.value,
              d.cardinality
            FROM node_facets nf
            JOIN facets f ON f.id = nf.facet_id
            JOIN dimensions d ON d.name = f.dimension
            WHERE nf.node_id = ?
            ORDER BY f.dimension, f.value
            "#,
        )
        .bind(node_id)
        .fetch_all(&self.pool)
        .await?;

        rows.into_iter().map(row_to_facet).collect()
    }

    /// Build the full navigation tree: every dimension with its facet values and the
    /// number of nodes currently reachable through each value.
    pub async fn navigation_tree(&self) -> Result<Vec<DimensionTree>, FacetRepoError> {
        let dimension_rows = sqlx::query(
            r#"
            SELECT name, description, cardinality
            FROM dimensions
            ORDER BY name
            "#,
        )
        .fetch_all(&self.pool)
        .await?;

        let facet_rows = sqlx::query(
            r#"
            SELECT
              f.id,
              f.dimension,
              f.value,
              COUNT(nf.node_id) AS node_count
            FROM facets f
            LEFT JOIN node_facets nf ON nf.facet_id = f.id
            GROUP BY f.id, f.dimension, f.value
            ORDER BY f.dimension, f.value
            "#,
        )
        .fetch_all(&self.pool)
        .await?;

        let mut facets_by_dimension: std::collections::BTreeMap<String, Vec<FacetCount>> =
            std::collections::BTreeMap::new();

        for row in facet_rows {
            let dimension: String = row.get("dimension");
            facets_by_dimension
                .entry(dimension.clone())
                .or_default()
                .push(FacetCount {
                    id: row.get("id"),
                    dimension,
                    value: row.get("value"),
                    node_count: row.get("node_count"),
                });
        }

        let mut tree = Vec::with_capacity(dimension_rows.len());

        for row in dimension_rows {
            let name: String = row.get("name");
            let cardinality_raw: String = row.get("cardinality");
            let cardinality = match cardinality_raw.as_str() {
                "single" => DimensionCardinality::Single,
                "multi" => DimensionCardinality::Multi,
                _ => return Err(FacetRepoError::InvalidDimensionCardinality(cardinality_raw)),
            };

            let facets = facets_by_dimension.remove(&name).unwrap_or_default();

            tree.push(DimensionTree {
                name,
                description: row.get("description"),
                cardinality,
                facets,
            });
        }

        Ok(tree)
    }

    pub async fn apply_facet(
        &self,
        node_id: &str,
        new_facet_id: &str,
        assigned_by: &str,
        confidence: Option<f64>,
        mode: FacetApplyMode,
    ) -> Result<FacetAssignmentOutcome, FacetRepoError> {
        let new_facet = self
            .get_facet(new_facet_id)
            .await?
            .ok_or_else(|| FacetRepoError::FacetNotFound(new_facet_id.to_string()))?;

        let current_facets = self.list_node_facets(node_id).await?;

        if current_facets.iter().any(|facet| facet.id == new_facet.id) {
            return Ok(FacetAssignmentOutcome::AlreadyPresent);
        }

        let same_dimension: Vec<Facet> = current_facets
            .into_iter()
            .filter(|facet| facet.dimension == new_facet.dimension)
            .collect();

        if new_facet.cardinality == DimensionCardinality::Single && !same_dimension.is_empty() {
            if mode == FacetApplyMode::AddOnly {
                return Err(FacetRepoError::FacetDimensionConflict {
                    dimension: new_facet.dimension,
                    existing_facet_id: same_dimension[0].id.clone(),
                    new_facet_id: new_facet.id,
                });
            }

            let mut tx = self.pool.begin().await?;

            for old_facet in &same_dimension {
                sqlx::query(
                    r#"
                    DELETE FROM node_facets
                    WHERE node_id = ? AND facet_id = ?
                    "#,
                )
                .bind(node_id)
                .bind(&old_facet.id)
                .execute(&mut *tx)
                .await?;
            }

            sqlx::query(
                r#"
                INSERT INTO node_facets (
                  node_id,
                  facet_id,
                  assigned_by,
                  confidence,
                  assigned_at
                )
                VALUES (?, ?, ?, ?, datetime('now'))
                "#,
            )
            .bind(node_id)
            .bind(&new_facet.id)
            .bind(assigned_by)
            .bind(confidence)
            .execute(&mut *tx)
            .await?;

            tx.commit().await?;

            return Ok(FacetAssignmentOutcome::Replaced {
                removed_facet_ids: same_dimension.into_iter().map(|facet| facet.id).collect(),
            });
        }

        sqlx::query(
            r#"
            INSERT OR IGNORE INTO node_facets (
              node_id,
              facet_id,
              assigned_by,
              confidence,
              assigned_at
            )
            VALUES (?, ?, ?, ?, datetime('now'))
            "#,
        )
        .bind(node_id)
        .bind(&new_facet.id)
        .bind(assigned_by)
        .bind(confidence)
        .execute(&self.pool)
        .await?;

        Ok(FacetAssignmentOutcome::Added)
    }
}

fn row_to_facet(row: sqlx::sqlite::SqliteRow) -> Result<Facet, FacetRepoError> {
    let cardinality_raw: String = row.get("cardinality");

    let cardinality = match cardinality_raw.as_str() {
        "single" => DimensionCardinality::Single,
        "multi" => DimensionCardinality::Multi,
        _ => return Err(FacetRepoError::InvalidDimensionCardinality(cardinality_raw)),
    };

    Ok(Facet {
        id: row.get("id"),
        dimension: row.get("dimension"),
        value: row.get("value"),
        cardinality,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::SqlitePool;

    async fn test_pool() -> SqlitePool {
        let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();

        sqlx::query(
            r#"
            CREATE TABLE dimensions (
              name TEXT PRIMARY KEY,
              description TEXT NOT NULL,
              cardinality TEXT NOT NULL
            );

            CREATE TABLE facets (
              id TEXT PRIMARY KEY,
              dimension TEXT NOT NULL,
              value TEXT NOT NULL
            );

            CREATE TABLE nodes (
              id TEXT PRIMARY KEY
            );

            CREATE TABLE node_facets (
              node_id TEXT NOT NULL,
              facet_id TEXT NOT NULL,
              assigned_by TEXT NOT NULL,
              confidence REAL,
              assigned_at TEXT NOT NULL,
              PRIMARY KEY (node_id, facet_id)
            );
            "#,
        )
        .execute(&pool)
        .await
        .unwrap();

        sqlx::query(
            r#"
            INSERT INTO dimensions (name, description, cardinality)
            VALUES
            ('status', 'Status', 'single'),
            ('topic', 'Topic', 'multi');

            INSERT INTO facets (id, dimension, value)
            VALUES
            ('facet_status_unpaid', 'status', 'unpaid'),
            ('facet_status_paid', 'status', 'paid'),
            ('facet_topic_data', 'topic', 'data'),
            ('facet_topic_hci', 'topic', 'hci');

            INSERT INTO nodes (id) VALUES ('node_1');
            "#,
        )
        .execute(&pool)
        .await
        .unwrap();

        pool
    }

    #[tokio::test]
    async fn get_facet_by_dimension_value_loads_facet() {
        let pool = test_pool().await;
        let repo = FacetRepository::new(pool);

        let facet = repo
            .get_facet_by_dimension_value("status", "paid")
            .await
            .unwrap()
            .unwrap();

        assert_eq!(facet.id, "facet_status_paid");
        assert_eq!(facet.cardinality, DimensionCardinality::Single);
    }

    #[tokio::test]
    async fn duplicate_assignment_is_idempotent() {
        let pool = test_pool().await;
        let repo = FacetRepository::new(pool.clone());

        let first = repo
            .apply_facet(
                "node_1",
                "facet_topic_data",
                "user",
                None,
                FacetApplyMode::AddOnly,
            )
            .await
            .unwrap();

        let second = repo
            .apply_facet(
                "node_1",
                "facet_topic_data",
                "user",
                None,
                FacetApplyMode::AddOnly,
            )
            .await
            .unwrap();

        assert_eq!(first, FacetAssignmentOutcome::Added);
        assert_eq!(second, FacetAssignmentOutcome::AlreadyPresent);

        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM node_facets")
            .fetch_one(&pool)
            .await
            .unwrap();

        assert_eq!(count, 1);
    }

    #[tokio::test]
    async fn single_dimension_conflict_errors_without_replace() {
        let pool = test_pool().await;
        let repo = FacetRepository::new(pool);

        repo.apply_facet(
            "node_1",
            "facet_status_unpaid",
            "user",
            None,
            FacetApplyMode::AddOnly,
        )
        .await
        .unwrap();

        let result = repo
            .apply_facet(
                "node_1",
                "facet_status_paid",
                "user",
                None,
                FacetApplyMode::AddOnly,
            )
            .await;

        assert!(matches!(
            result,
            Err(FacetRepoError::FacetDimensionConflict { .. })
        ));
    }

    #[tokio::test]
    async fn replace_mode_swaps_single_dimension_value() {
        let pool = test_pool().await;
        let repo = FacetRepository::new(pool);

        repo.apply_facet(
            "node_1",
            "facet_status_unpaid",
            "user",
            None,
            FacetApplyMode::AddOnly,
        )
        .await
        .unwrap();

        let outcome = repo
            .apply_facet(
                "node_1",
                "facet_status_paid",
                "user",
                None,
                FacetApplyMode::ReplaceWithinDimension,
            )
            .await
            .unwrap();

        assert_eq!(
            outcome,
            FacetAssignmentOutcome::Replaced {
                removed_facet_ids: vec!["facet_status_unpaid".to_string()]
            }
        );

        let facets = repo.list_node_facets("node_1").await.unwrap();

        assert_eq!(facets.len(), 1);
        assert_eq!(facets[0].id, "facet_status_paid");
    }

    #[tokio::test]
    async fn multi_dimension_allows_multiple_values() {
        let pool = test_pool().await;
        let repo = FacetRepository::new(pool);

        repo.apply_facet(
            "node_1",
            "facet_topic_data",
            "user",
            None,
            FacetApplyMode::AddOnly,
        )
        .await
        .unwrap();

        repo.apply_facet(
            "node_1",
            "facet_topic_hci",
            "user",
            None,
            FacetApplyMode::AddOnly,
        )
        .await
        .unwrap();

        let facets = repo.list_node_facets("node_1").await.unwrap();

        assert_eq!(facets.len(), 2);
    }
}
