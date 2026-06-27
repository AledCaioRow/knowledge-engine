use axum::{
    Router,
    routing::{get, post},
};
use tower_http::{cors::CorsLayer, trace::TraceLayer};

pub mod definitions;
pub mod health;
pub mod ingest;
pub mod navigator;
pub mod nodes;
pub mod state;

use state::AppState;

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health::health))
        .route("/ingest", post(ingest::ingest_file))
        .route("/nodes", get(nodes::list_nodes))
        .route("/nodes/{id}", get(nodes::get_node))
        .route("/nodes/{id}/content", get(nodes::get_node_content))
        .route("/definitions", get(definitions::list_definitions))
        .route("/navigator", get(navigator::navigator))
        // CORS is permissive because the engine is local-first and single-user; a local
        // desktop/web UI on another port must be able to call it. Tighten before any
        // multi-user or networked deployment.
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
