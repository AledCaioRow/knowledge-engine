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
    ops::{self, BundleReceipt, Operation},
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

fn default_actor() -> String {
    "user".to_string()
}

/// Identify a facet either directly by id, or by its (dimension, value) pair.
#[derive(Debug, Deserialize)]
pub struct AssignFacetRequest {
    pub facet_id: Option<String>,
    pub dimension: Option<String>,
    pub value: Option<String>,
    #[serde(default = "default_actor")]
    pub actor: String,
}

#[derive(Debug, Serialize)]
pub struct FacetMutationResponse {
    pub receipt: BundleReceipt,
    pub facets: Vec<Facet>,
}

async fn resolve_facet_id(
    facet_repo: &FacetRepository,
    request: &AssignFacetRequest,
) -> Result<String, AppError> {
    if let Some(facet_id) = &request.facet_id {
        return Ok(facet_id.clone());
    }

    match (&request.dimension, &request.value) {
        (Some(dimension), Some(value)) => facet_repo
            .get_facet_by_dimension_value(dimension, value)
            .await?
            .map(|facet| facet.id)
            .ok_or_else(|| AppError::not_found(format!("facet not found: {dimension}:{value}"))),
        _ => Err(AppError::BadRequest(
            "provide either 'facet_id', or both 'dimension' and 'value'".to_string(),
        )),
    }
}

/// POST /nodes/:id/facets — tag a node with a facet (via the operation layer, so it is
/// validated, undoable, and audited). Returns the node's facets after the change.
pub async fn add_facet(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<AssignFacetRequest>,
) -> Result<Json<FacetMutationResponse>, AppError> {
    let facet_repo = FacetRepository::new(state.db_pool.clone());
    let facet_id = resolve_facet_id(&facet_repo, &request).await?;

    let receipt = ops::apply_operation_bundle(
        &state.db_pool,
        &request.actor,
        vec![Operation::AddFacet {
            node_id: id.clone(),
            facet_id,
        }],
    )
    .await?;

    let facets = facet_repo.list_node_facets(&id).await?;
    Ok(Json(FacetMutationResponse { receipt, facets }))
}

/// DELETE /nodes/:id/facets/:facet_id — remove a facet from a node (via the operation
/// layer). Returns the node's facets after the change.
pub async fn remove_facet(
    State(state): State<AppState>,
    Path((id, facet_id)): Path<(String, String)>,
) -> Result<Json<FacetMutationResponse>, AppError> {
    let receipt = ops::apply_operation_bundle(
        &state.db_pool,
        "user",
        vec![Operation::RemoveFacet {
            node_id: id.clone(),
            facet_id,
        }],
    )
    .await?;

    let facet_repo = FacetRepository::new(state.db_pool.clone());
    let facets = facet_repo.list_node_facets(&id).await?;
    Ok(Json(FacetMutationResponse { receipt, facets }))
}
