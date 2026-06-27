use axum::{
    Json,
    body::Body,
    extract::{Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};

use crate::{
    api::state::AppState,
    error::AppError,
    model::{facet::Facet, node::Node},
    storage::repositories::{facet_repo::FacetRepository, node_repo::NodeRepository},
};

const DEFAULT_LIMIT: i64 = 100;
const MAX_LIMIT: i64 = 500;

#[derive(Debug, Deserialize)]
pub struct ListNodesQuery {
    /// Optional computed route: filter to nodes carrying this facet dimension...
    pub dimension: Option<String>,
    /// ...and this facet value. Both must be present to filter.
    pub value: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct NodeListResponse {
    pub nodes: Vec<Node>,
    pub count: usize,
    /// Echoes back the route that produced this list, when one was applied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub route: Option<RouteEcho>,
}

#[derive(Debug, Serialize)]
pub struct RouteEcho {
    pub dimension: String,
    pub value: String,
}

#[derive(Debug, Serialize)]
pub struct NodeDetailResponse {
    pub node: Node,
    pub facets: Vec<Facet>,
}

/// GET /nodes
/// GET /nodes?dimension=format&value=pdf   (faceted route)
pub async fn list_nodes(
    State(state): State<AppState>,
    Query(query): Query<ListNodesQuery>,
) -> Result<Json<NodeListResponse>, AppError> {
    let node_repo = NodeRepository::new(state.db_pool.clone());

    let limit = query.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let offset = query.offset.unwrap_or(0).max(0);

    let (nodes, route) = match (query.dimension, query.value) {
        (Some(dimension), Some(value)) => {
            let nodes = node_repo
                .list_nodes_by_facet(&dimension, &value, limit, offset)
                .await?;
            (nodes, Some(RouteEcho { dimension, value }))
        }
        (Some(_), None) | (None, Some(_)) => {
            return Err(AppError::BadRequest(
                "both 'dimension' and 'value' are required to filter by route".to_string(),
            ));
        }
        (None, None) => (node_repo.list_nodes(limit, offset).await?, None),
    };

    Ok(Json(NodeListResponse {
        count: nodes.len(),
        nodes,
        route,
    }))
}

/// GET /nodes/:id  — the node plus its applied facets, in one call for a detail panel.
pub async fn get_node(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<NodeDetailResponse>, AppError> {
    let node_repo = NodeRepository::new(state.db_pool.clone());
    let facet_repo = FacetRepository::new(state.db_pool.clone());

    let node = node_repo
        .get_node(&id)
        .await?
        .ok_or_else(|| AppError::not_found(format!("node not found: {id}")))?;

    let facets = facet_repo.list_node_facets(&id).await?;

    Ok(Json(NodeDetailResponse { node, facets }))
}

/// GET /nodes/:id/content — stream the original stored bytes back to the client.
/// Honest about absence: a node with no blob (concept, external_ref) returns 404.
pub async fn get_node_content(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, AppError> {
    let node_repo = NodeRepository::new(state.db_pool.clone());

    let node = node_repo
        .get_node(&id)
        .await?
        .ok_or_else(|| AppError::not_found(format!("node not found: {id}")))?;

    let content_hash = node
        .content_hash
        .ok_or_else(|| AppError::not_found(format!("node {id} has no stored bytes to download")))?;

    let bytes = state.blob_store.get_bytes(&content_hash)?;

    let mime = node
        .mime
        .unwrap_or_else(|| "application/octet-stream".to_string());

    let disposition = format!("inline; filename=\"{}\"", sanitize_filename(&node.title));

    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, mime),
            (header::CONTENT_DISPOSITION, disposition),
        ],
        Body::from(bytes),
    )
        .into_response())
}

/// Keep a Content-Disposition filename free of quotes/control characters.
fn sanitize_filename(title: &str) -> String {
    title
        .chars()
        .map(|c| if c.is_control() || c == '"' { '_' } else { c })
        .collect()
}
