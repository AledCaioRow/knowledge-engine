use axum::{Json, extract::State};
use serde::Serialize;

use crate::{
    api::state::AppState,
    error::AppError,
    storage::repositories::facet_repo::{DimensionTree, FacetRepository},
};

#[derive(Debug, Serialize)]
pub struct NavigatorResponse {
    /// One entry per facet dimension, each with its values and live node counts.
    /// This is the route tree the keyboard-first Navigator renders.
    pub dimensions: Vec<DimensionTree>,
}

/// GET /navigator — everything needed to draw the route tree in one call.
pub async fn navigator(State(state): State<AppState>) -> Result<Json<NavigatorResponse>, AppError> {
    let facet_repo = FacetRepository::new(state.db_pool.clone());
    let dimensions = facet_repo.navigation_tree().await?;

    Ok(Json(NavigatorResponse { dimensions }))
}
