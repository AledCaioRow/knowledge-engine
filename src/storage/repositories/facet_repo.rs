use crate::model::facet::{DimensionCardinality, Facet, FacetApplyMode, FacetAssignmentOutcome};
use sqlx::{Row, SqlitePool};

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
