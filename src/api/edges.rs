use axum::{
    Json,
    extract::{Path, State},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    api::state::AppState,
    error::AppError,
    ops::{self, BundleReceipt, Operation},
    storage::repositories::edge_repo::{EdgeRepository, LinksView},
};

/// GET /nodes/:id/links — the Links View: every relationship touching this node,
/// grouped into outgoing and incoming, with neighbour titles for display.
pub async fn get_links(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<LinksView>, AppError> {
    let edge_repo = EdgeRepository::new(state.db_pool.clone());
    let links = edge_repo.links_for_node(&id).await?;
    Ok(Json(links))
}

fn default_actor() -> String {
    "user".to_string()
}

/// Convenience body for creating one edge. Internally this becomes a single-operation
/// bundle so it still flows through the operation layer (validation, undo, audit).
#[derive(Debug, Deserialize)]
pub struct CreateEdgeRequest {
    pub to_node_id: String,
    pub edge_type: String,
    #[serde(default)]
    pub metadata: Value,
    #[serde(default = "default_actor")]
    pub actor: String,
}

#[derive(Debug, Serialize)]
pub struct EdgeMutationResponse {
    pub receipt: BundleReceipt,
    pub links: LinksView,
}

/// POST /nodes/:id/edges — create an edge from this node to another.
pub async fn create_edge(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<CreateEdgeRequest>,
) -> Result<Json<EdgeMutationResponse>, AppError> {
    let receipt = ops::apply_operation_bundle(
        &state.db_pool,
        &request.actor,
        vec![Operation::CreateEdge {
            from_node_id: id.clone(),
            to_node_id: request.to_node_id,
            edge_type: request.edge_type,
            metadata: request.metadata,
            edge_id: None,
        }],
    )
    .await?;

    let edge_repo = EdgeRepository::new(state.db_pool.clone());
    let links = edge_repo.links_for_node(&id).await?;

    Ok(Json(EdgeMutationResponse { receipt, links }))
}
