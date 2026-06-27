use axum::{
    Router,
    routing::{get, post},
};

pub mod health;
pub mod ingest;
pub mod state;

use state::AppState;

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health::health))
        .route("/ingest", post(ingest::ingest_file))
        .with_state(state)
}
