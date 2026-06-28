use axum::{
    Json,
    extract::{Path, Query, State},
};
use serde::{Deserialize, Serialize};

use crate::{
    api::state::AppState,
    error::AppError,
    ops::{self, BundleReceipt, BundleSummary, Operation},
};

const DEFAULT_HISTORY_LIMIT: i64 = 100;
const MAX_HISTORY_LIMIT: i64 = 500;

fn default_actor() -> String {
    "user".to_string()
}

/// Canonical mutation entry point. Every structural change (facets, edges) can be
/// expressed as a bundle of operations and applied atomically here. This is also the
/// only door an AI/MCP client should use to change the graph (architecture rule 28).
#[derive(Debug, Deserialize)]
pub struct ApplyBundleRequest {
    #[serde(default = "default_actor")]
    pub actor: String,
    pub operations: Vec<Operation>,
}

#[derive(Debug, Serialize)]
pub struct HistoryResponse {
    pub bundles: Vec<BundleSummary>,
    pub count: usize,
}

#[derive(Debug, Deserialize)]
pub struct HistoryQuery {
    pub limit: Option<i64>,
}

/// POST /operations — apply a validated operation bundle in one transaction.
pub async fn apply_bundle(
    State(state): State<AppState>,
    Json(request): Json<ApplyBundleRequest>,
) -> Result<Json<BundleReceipt>, AppError> {
    let receipt =
        ops::apply_operation_bundle(&state.db_pool, &request.actor, request.operations).await?;
    Ok(Json(receipt))
}

/// POST /operations/:id/undo — replay a bundle's inverse operations.
pub async fn undo_bundle(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<BundleReceipt>, AppError> {
    let receipt = ops::undo_operation_bundle(&state.db_pool, &id).await?;
    Ok(Json(receipt))
}

/// GET /operations — recent bundle history (for an undo stack / audit view).
pub async fn list_operations(
    State(state): State<AppState>,
    Query(query): Query<HistoryQuery>,
) -> Result<Json<HistoryResponse>, AppError> {
    let limit = query
        .limit
        .unwrap_or(DEFAULT_HISTORY_LIMIT)
        .clamp(1, MAX_HISTORY_LIMIT);
    let bundles = ops::list_bundles(&state.db_pool, limit).await?;
    Ok(Json(HistoryResponse {
        count: bundles.len(),
        bundles,
    }))
}
