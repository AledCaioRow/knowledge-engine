//! Operation-bundle layer.
//!
//! Every user/AI structural change to the graph (facet assignments, edges) goes through
//! this module. It is the *only* writer for those changes. Guarantees, per
//! `docs/ARCHITECTURE_LOCK.md`:
//!
//! - 19: a bundle applies in one transaction.
//! - 20: every operation is validated before any operation is applied.
//! - 21: any operation failure rolls back the whole bundle.
//! - 22: every applied bundle is logged with inverse operations for undo.
//! - 28: AI may propose changes only through this layer — no raw SQL elsewhere.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Row, Sqlite, SqlitePool, Transaction};
use ulid::Ulid;

#[derive(Debug, thiserror::Error)]
pub enum OpsError {
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),

    #[error("could not serialize operations: {0}")]
    Serialize(#[from] serde_json::Error),

    #[error("a bundle must contain at least one operation")]
    EmptyBundle,

    #[error("invalid actor '{0}' (expected system, user, or ai)")]
    InvalidActor(String),

    #[error("node not found: {0}")]
    NodeNotFound(String),

    #[error("facet not found: {0}")]
    FacetNotFound(String),

    #[error("edge not found: {0}")]
    EdgeNotFound(String),

    #[error("edge type not found: {0}")]
    EdgeTypeNotFound(String),

    #[error(
        "edge type '{edge_type}' is not allowed by definition {definition_id}@v{definition_version}"
    )]
    EdgeTypeNotAllowed {
        edge_type: String,
        definition_id: String,
        definition_version: i64,
    },

    #[error("edge already exists: {from_node_id} -[{edge_type}]-> {to_node_id}")]
    EdgeAlreadyExists {
        from_node_id: String,
        to_node_id: String,
        edge_type: String,
    },

    #[error(
        "facet dimension conflict: node {node_id} already holds a value in dimension '{dimension}'"
    )]
    FacetDimensionConflict { node_id: String, dimension: String },

    #[error(
        "edge '{edge_type}' from {from_node_id} to {to_node_id} would create a cycle in an acyclic relationship"
    )]
    WouldCreateCycle {
        from_node_id: String,
        to_node_id: String,
        edge_type: String,
    },

    #[error("operation bundle not found: {0}")]
    BundleNotFound(String),

    #[error("operation bundle {0} is not in an applied state and cannot be undone")]
    BundleNotApplied(String),
}

/// A single structural change. Serialized form is tagged, e.g.
/// `{ "op": "create_edge", "from_node_id": "...", "to_node_id": "...", "edge_type": "RELATED" }`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Operation {
    AddFacet {
        node_id: String,
        facet_id: String,
    },
    RemoveFacet {
        node_id: String,
        facet_id: String,
    },
    CreateEdge {
        from_node_id: String,
        to_node_id: String,
        edge_type: String,
        #[serde(default)]
        metadata: Value,
        /// Optional explicit id. Used so undo can restore a deleted edge with its id.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        edge_id: Option<String>,
    },
    DeleteEdge {
        edge_id: String,
    },
}

impl Operation {
    fn name(&self) -> &'static str {
        match self {
            Operation::AddFacet { .. } => "add_facet",
            Operation::RemoveFacet { .. } => "remove_facet",
            Operation::CreateEdge { .. } => "create_edge",
            Operation::DeleteEdge { .. } => "delete_edge",
        }
    }

    /// Additive operations are `normal` risk; removals are `amber` (they may disrupt
    /// navigation or break references).
    fn is_destructive(&self) -> bool {
        matches!(
            self,
            Operation::RemoveFacet { .. } | Operation::DeleteEdge { .. }
        )
    }
}

/// What an applied or reverted bundle returns to the caller.
#[derive(Debug, Clone, Serialize)]
pub struct BundleReceipt {
    pub bundle_id: String,
    pub status: String,
    pub risk_level: String,
    pub actor: String,
    pub operation_count: usize,
    /// Operations that actually changed state (idempotent no-ops are excluded).
    pub applied_changes: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct BundleSummary {
    pub id: String,
    pub actor: String,
    pub risk_level: String,
    pub status: String,
    pub operations: Value,
    pub created_at: String,
    pub applied_at: String,
    pub reverted_at: Option<String>,
}

fn validate_actor(actor: &str) -> Result<(), OpsError> {
    match actor {
        "system" | "user" | "ai" => Ok(()),
        other => Err(OpsError::InvalidActor(other.to_string())),
    }
}

fn risk_for(operations: &[Operation]) -> &'static str {
    if operations.iter().any(Operation::is_destructive) {
        "amber"
    } else {
        "normal"
    }
}

/// Apply a bundle: validate every operation, then apply every operation, all inside one
/// transaction. Records the bundle and its inverse operations so it can be undone.
pub async fn apply_operation_bundle(
    pool: &SqlitePool,
    actor: &str,
    operations: Vec<Operation>,
) -> Result<BundleReceipt, OpsError> {
    if operations.is_empty() {
        return Err(OpsError::EmptyBundle);
    }
    validate_actor(actor)?;

    let risk_level = risk_for(&operations);
    let mut tx = pool.begin().await?;

    // Phase 1 — validate all before applying any (rule 20).
    for operation in &operations {
        validate_operation(&mut tx, operation).await?;
    }

    // Phase 2 — apply, collecting the inverse of each real change.
    let mut inverses: Vec<Operation> = Vec::new();
    for operation in &operations {
        if let Some(inverse) = apply_operation(&mut tx, actor, operation).await? {
            inverses.push(inverse);
        }
    }
    // Undo replays inverses in reverse order of application.
    inverses.reverse();

    let bundle_id = Ulid::new().to_string();
    let operations_json = serde_json::to_string(&operations)?;
    let inverse_json = serde_json::to_string(&inverses)?;

    sqlx::query(
        r#"
        INSERT INTO operation_bundles
          (id, actor, risk_level, status, operations, inverse_operations, created_at, applied_at)
        VALUES (?, ?, ?, 'applied', ?, ?, datetime('now'), datetime('now'))
        "#,
    )
    .bind(&bundle_id)
    .bind(actor)
    .bind(risk_level)
    .bind(&operations_json)
    .bind(&inverse_json)
    .execute(&mut *tx)
    .await?;

    for operation in &operations {
        let payload = serde_json::to_string(operation)?;
        sqlx::query(
            r#"
            INSERT INTO change_log (bundle_id, actor, op, payload, inverse, risk, status, created_at)
            VALUES (?, ?, ?, ?, ?, ?, 'applied', datetime('now'))
            "#,
        )
        .bind(&bundle_id)
        .bind(actor)
        .bind(operation.name())
        .bind(&payload)
        .bind(&inverse_json)
        .bind(risk_level)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;

    Ok(BundleReceipt {
        bundle_id,
        status: "applied".to_string(),
        risk_level: risk_level.to_string(),
        actor: actor.to_string(),
        operation_count: operations.len(),
        applied_changes: inverses.len(),
    })
}

/// Undo a previously applied bundle by replaying its stored inverse operations in one
/// transaction, then marking the bundle reverted.
pub async fn undo_operation_bundle(
    pool: &SqlitePool,
    bundle_id: &str,
) -> Result<BundleReceipt, OpsError> {
    let row = sqlx::query(
        r#"
        SELECT actor, risk_level, status, inverse_operations
        FROM operation_bundles
        WHERE id = ?
        "#,
    )
    .bind(bundle_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| OpsError::BundleNotFound(bundle_id.to_string()))?;

    let status: String = row.get("status");
    if status != "applied" {
        return Err(OpsError::BundleNotApplied(bundle_id.to_string()));
    }

    let actor: String = row.get("actor");
    let risk_level: String = row.get("risk_level");
    let inverse_raw: String = row.get("inverse_operations");
    let inverses: Vec<Operation> = serde_json::from_str(&inverse_raw)?;

    let mut tx = pool.begin().await?;

    for operation in &inverses {
        validate_operation(&mut tx, operation).await?;
    }

    let mut applied = 0usize;
    for operation in &inverses {
        if apply_operation(&mut tx, &actor, operation).await?.is_some() {
            applied += 1;
        }
    }

    sqlx::query(
        r#"
        UPDATE operation_bundles
        SET status = 'reverted', reverted_at = datetime('now')
        WHERE id = ?
        "#,
    )
    .bind(bundle_id)
    .execute(&mut *tx)
    .await?;

    sqlx::query("UPDATE change_log SET status = 'reverted' WHERE bundle_id = ?")
        .bind(bundle_id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    Ok(BundleReceipt {
        bundle_id: bundle_id.to_string(),
        status: "reverted".to_string(),
        risk_level,
        actor,
        operation_count: inverses.len(),
        applied_changes: applied,
    })
}

pub async fn list_bundles(pool: &SqlitePool, limit: i64) -> Result<Vec<BundleSummary>, OpsError> {
    let rows = sqlx::query(
        r#"
        SELECT id, actor, risk_level, status, operations, created_at, applied_at, reverted_at
        FROM operation_bundles
        ORDER BY created_at DESC, id DESC
        LIMIT ?
        "#,
    )
    .bind(limit)
    .fetch_all(pool)
    .await?;

    rows.into_iter()
        .map(|row| {
            let operations_raw: String = row.get("operations");
            let operations: Value = serde_json::from_str(&operations_raw).unwrap_or(Value::Null);
            Ok(BundleSummary {
                id: row.get("id"),
                actor: row.get("actor"),
                risk_level: row.get("risk_level"),
                status: row.get("status"),
                operations,
                created_at: row.get("created_at"),
                applied_at: row.get("applied_at"),
                reverted_at: row.get("reverted_at"),
            })
        })
        .collect()
}

// ----- validation (read-only, runs first) -----

async fn validate_operation(
    tx: &mut Transaction<'_, Sqlite>,
    operation: &Operation,
) -> Result<(), OpsError> {
    match operation {
        Operation::AddFacet { node_id, facet_id } => {
            ensure_node_exists(tx, node_id).await?;
            let dimension = facet_dimension(tx, facet_id).await?;
            ensure_no_single_dimension_conflict(tx, node_id, facet_id, &dimension).await?;
        }
        Operation::RemoveFacet { node_id, facet_id } => {
            ensure_node_exists(tx, node_id).await?;
            // Confirm the facet itself is real; removing an unassigned facet is a no-op.
            facet_dimension(tx, facet_id).await?;
        }
        Operation::CreateEdge {
            from_node_id,
            to_node_id,
            edge_type,
            ..
        } => {
            ensure_node_exists(tx, from_node_id).await?;
            ensure_node_exists(tx, to_node_id).await?;
            ensure_edge_type_allowed(tx, from_node_id, edge_type).await?;
            ensure_edge_absent(tx, from_node_id, to_node_id, edge_type).await?;
            if edge_type_is_acyclic(tx, edge_type).await?
                && would_create_cycle(tx, from_node_id, to_node_id, edge_type).await?
            {
                return Err(OpsError::WouldCreateCycle {
                    from_node_id: from_node_id.clone(),
                    to_node_id: to_node_id.clone(),
                    edge_type: edge_type.clone(),
                });
            }
        }
        Operation::DeleteEdge { edge_id } => {
            ensure_edge_exists(tx, edge_id).await?;
        }
    }
    Ok(())
}

// ----- application (returns the inverse of a real change, or None for a no-op) -----

async fn apply_operation(
    tx: &mut Transaction<'_, Sqlite>,
    actor: &str,
    operation: &Operation,
) -> Result<Option<Operation>, OpsError> {
    match operation {
        Operation::AddFacet { node_id, facet_id } => {
            if facet_is_assigned(tx, node_id, facet_id).await? {
                return Ok(None); // idempotent
            }
            sqlx::query(
                r#"
                INSERT INTO node_facets (node_id, facet_id, assigned_by, confidence, assigned_at)
                VALUES (?, ?, ?, NULL, datetime('now'))
                "#,
            )
            .bind(node_id)
            .bind(facet_id)
            .bind(actor)
            .execute(&mut **tx)
            .await?;
            Ok(Some(Operation::RemoveFacet {
                node_id: node_id.clone(),
                facet_id: facet_id.clone(),
            }))
        }
        Operation::RemoveFacet { node_id, facet_id } => {
            if !facet_is_assigned(tx, node_id, facet_id).await? {
                return Ok(None); // nothing to remove
            }
            sqlx::query("DELETE FROM node_facets WHERE node_id = ? AND facet_id = ?")
                .bind(node_id)
                .bind(facet_id)
                .execute(&mut **tx)
                .await?;
            Ok(Some(Operation::AddFacet {
                node_id: node_id.clone(),
                facet_id: facet_id.clone(),
            }))
        }
        Operation::CreateEdge {
            from_node_id,
            to_node_id,
            edge_type,
            metadata,
            edge_id,
        } => {
            let id = edge_id.clone().unwrap_or_else(|| Ulid::new().to_string());
            let metadata = if metadata.is_null() {
                json!({})
            } else {
                metadata.clone()
            };
            let metadata_str = serde_json::to_string(&metadata)?;
            sqlx::query(
                r#"
                INSERT INTO edges (id, from_node_id, to_node_id, edge_type, metadata, assigned_by, created_at)
                VALUES (?, ?, ?, ?, ?, ?, datetime('now'))
                "#,
            )
            .bind(&id)
            .bind(from_node_id)
            .bind(to_node_id)
            .bind(edge_type)
            .bind(&metadata_str)
            .bind(actor)
            .execute(&mut **tx)
            .await?;
            Ok(Some(Operation::DeleteEdge { edge_id: id }))
        }
        Operation::DeleteEdge { edge_id } => {
            let row = sqlx::query(
                "SELECT from_node_id, to_node_id, edge_type, metadata FROM edges WHERE id = ?",
            )
            .bind(edge_id)
            .fetch_optional(&mut **tx)
            .await?;

            let Some(row) = row else {
                return Ok(None); // already gone
            };

            let from_node_id: String = row.get("from_node_id");
            let to_node_id: String = row.get("to_node_id");
            let edge_type: String = row.get("edge_type");
            let metadata_raw: String = row.get("metadata");
            let metadata: Value = serde_json::from_str(&metadata_raw).unwrap_or(json!({}));

            sqlx::query("DELETE FROM edges WHERE id = ?")
                .bind(edge_id)
                .execute(&mut **tx)
                .await?;

            Ok(Some(Operation::CreateEdge {
                from_node_id,
                to_node_id,
                edge_type,
                metadata,
                edge_id: Some(edge_id.clone()),
            }))
        }
    }
}

// ----- small SQL helpers (all run within the bundle transaction) -----

async fn ensure_node_exists(
    tx: &mut Transaction<'_, Sqlite>,
    node_id: &str,
) -> Result<(), OpsError> {
    let exists = sqlx::query("SELECT 1 FROM nodes WHERE id = ?")
        .bind(node_id)
        .fetch_optional(&mut **tx)
        .await?
        .is_some();
    if exists {
        Ok(())
    } else {
        Err(OpsError::NodeNotFound(node_id.to_string()))
    }
}

async fn facet_dimension(
    tx: &mut Transaction<'_, Sqlite>,
    facet_id: &str,
) -> Result<String, OpsError> {
    sqlx::query("SELECT dimension FROM facets WHERE id = ?")
        .bind(facet_id)
        .fetch_optional(&mut **tx)
        .await?
        .map(|row| row.get::<String, _>("dimension"))
        .ok_or_else(|| OpsError::FacetNotFound(facet_id.to_string()))
}

async fn facet_is_assigned(
    tx: &mut Transaction<'_, Sqlite>,
    node_id: &str,
    facet_id: &str,
) -> Result<bool, OpsError> {
    Ok(
        sqlx::query("SELECT 1 FROM node_facets WHERE node_id = ? AND facet_id = ?")
            .bind(node_id)
            .bind(facet_id)
            .fetch_optional(&mut **tx)
            .await?
            .is_some(),
    )
}

async fn ensure_no_single_dimension_conflict(
    tx: &mut Transaction<'_, Sqlite>,
    node_id: &str,
    facet_id: &str,
    dimension: &str,
) -> Result<(), OpsError> {
    let conflict = sqlx::query(
        r#"
        SELECT 1
        FROM node_facets nf
        JOIN facets f ON f.id = nf.facet_id
        JOIN dimensions d ON d.name = f.dimension
        WHERE nf.node_id = ?
          AND f.dimension = ?
          AND d.cardinality = 'single'
          AND nf.facet_id != ?
        "#,
    )
    .bind(node_id)
    .bind(dimension)
    .bind(facet_id)
    .fetch_optional(&mut **tx)
    .await?
    .is_some();

    if conflict {
        Err(OpsError::FacetDimensionConflict {
            node_id: node_id.to_string(),
            dimension: dimension.to_string(),
        })
    } else {
        Ok(())
    }
}

async fn ensure_edge_type_allowed(
    tx: &mut Transaction<'_, Sqlite>,
    from_node_id: &str,
    edge_type: &str,
) -> Result<(), OpsError> {
    // The edge type must exist...
    let type_exists = sqlx::query("SELECT 1 FROM edge_types WHERE name = ?")
        .bind(edge_type)
        .fetch_optional(&mut **tx)
        .await?
        .is_some();
    if !type_exists {
        return Err(OpsError::EdgeTypeNotFound(edge_type.to_string()));
    }

    // ...and be permitted by the source node's definition (rule 16).
    let row = sqlx::query(
        r#"
        SELECT d.id AS def_id, d.version AS def_version, d.allowed_edge_types AS allowed
        FROM nodes n
        JOIN definitions d ON d.id = n.definition_id AND d.version = n.definition_version
        WHERE n.id = ?
        "#,
    )
    .bind(from_node_id)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(|| OpsError::NodeNotFound(from_node_id.to_string()))?;

    let allowed_raw: String = row.get("allowed");
    let allowed: Vec<String> = serde_json::from_str(&allowed_raw).unwrap_or_default();

    if allowed.iter().any(|t| t == edge_type) {
        Ok(())
    } else {
        Err(OpsError::EdgeTypeNotAllowed {
            edge_type: edge_type.to_string(),
            definition_id: row.get("def_id"),
            definition_version: row.get("def_version"),
        })
    }
}

async fn ensure_edge_absent(
    tx: &mut Transaction<'_, Sqlite>,
    from_node_id: &str,
    to_node_id: &str,
    edge_type: &str,
) -> Result<(), OpsError> {
    let exists = sqlx::query(
        "SELECT 1 FROM edges WHERE from_node_id = ? AND to_node_id = ? AND edge_type = ?",
    )
    .bind(from_node_id)
    .bind(to_node_id)
    .bind(edge_type)
    .fetch_optional(&mut **tx)
    .await?
    .is_some();

    if exists {
        Err(OpsError::EdgeAlreadyExists {
            from_node_id: from_node_id.to_string(),
            to_node_id: to_node_id.to_string(),
            edge_type: edge_type.to_string(),
        })
    } else {
        Ok(())
    }
}

async fn ensure_edge_exists(
    tx: &mut Transaction<'_, Sqlite>,
    edge_id: &str,
) -> Result<(), OpsError> {
    let exists = sqlx::query("SELECT 1 FROM edges WHERE id = ?")
        .bind(edge_id)
        .fetch_optional(&mut **tx)
        .await?
        .is_some();
    if exists {
        Ok(())
    } else {
        Err(OpsError::EdgeNotFound(edge_id.to_string()))
    }
}

async fn edge_type_is_acyclic(
    tx: &mut Transaction<'_, Sqlite>,
    edge_type: &str,
) -> Result<bool, OpsError> {
    let acyclic: Option<i64> = sqlx::query_scalar("SELECT acyclic FROM edge_types WHERE name = ?")
        .bind(edge_type)
        .fetch_optional(&mut **tx)
        .await?;
    Ok(acyclic.unwrap_or(0) == 1)
}

/// Would adding `from -[edge_type]-> to` create a cycle? It does if `to` can already reach
/// `from` through edges of the same type (a self-loop counts).
async fn would_create_cycle(
    tx: &mut Transaction<'_, Sqlite>,
    from_node_id: &str,
    to_node_id: &str,
    edge_type: &str,
) -> Result<bool, OpsError> {
    let row = sqlx::query(
        r#"
        WITH RECURSIVE reachable(id) AS (
          SELECT ?
          UNION
          SELECT e.to_node_id
          FROM edges e
          JOIN reachable r ON e.from_node_id = r.id
          WHERE e.edge_type = ?
        )
        SELECT 1 FROM reachable WHERE id = ? LIMIT 1
        "#,
    )
    .bind(to_node_id)
    .bind(edge_type)
    .bind(from_node_id)
    .fetch_optional(&mut **tx)
    .await?;

    Ok(row.is_some())
}

#[cfg(test)]
mod tests;
