use axum::{
    Router,
    extract::DefaultBodyLimit,
    routing::{delete, get, post},
};
use tower_http::{cors::CorsLayer, trace::TraceLayer};

pub mod definitions;
pub mod edges;
pub mod health;
pub mod ingest;
pub mod navigator;
pub mod nodes;
pub mod operations;
pub mod state;

use state::AppState;

/// Upper bound on an uploaded file, in bytes. Generous for documents, but bounded so a
/// single request cannot exhaust memory (ingest buffers the whole body).
const MAX_UPLOAD_BYTES: usize = 64 * 1024 * 1024;

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health::health))
        .route(
            "/ingest",
            post(ingest::ingest_file).layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES)),
        )
        // Nodes — read + content.
        .route("/nodes", get(nodes::list_nodes))
        .route("/nodes/{id}", get(nodes::get_node))
        .route("/nodes/{id}/content", get(nodes::get_node_content))
        // Nodes — facet tagging (through the operation layer).
        .route("/nodes/{id}/facets", post(nodes::add_facet))
        .route("/nodes/{id}/facets/{facet_id}", delete(nodes::remove_facet))
        // Relationships — Links View + edge creation.
        .route("/nodes/{id}/links", get(edges::get_links))
        .route("/nodes/{id}/edges", post(edges::create_edge))
        // Types + navigation.
        .route("/definitions", get(definitions::list_definitions))
        .route("/navigator", get(navigator::navigator))
        // Operation bundles — canonical mutation + undo + history.
        .route("/operations", get(operations::list_operations))
        .route("/operations", post(operations::apply_bundle))
        .route("/operations/{id}/undo", post(operations::undo_bundle))
        // CORS is permissive because the engine is local-first and single-user; a local
        // desktop/web UI on another port must be able to call it. Tighten before any
        // multi-user or networked deployment.
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
