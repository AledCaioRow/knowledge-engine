use axum::{Json, extract::State};
use serde::Serialize;

use crate::{
    api::state::AppState, error::AppError, model::definition::Definition,
    storage::repositories::definition_repo::DefinitionRepository,
};

#[derive(Debug, Serialize)]
pub struct DefinitionListResponse {
    pub definitions: Vec<Definition>,
    pub count: usize,
}

/// GET /definitions — the governed, versioned types a UI can offer/filter by.
pub async fn list_definitions(
    State(state): State<AppState>,
) -> Result<Json<DefinitionListResponse>, AppError> {
    let definition_repo = DefinitionRepository::new(state.db_pool.clone());
    let definitions = definition_repo.list_definitions().await?;

    Ok(Json(DefinitionListResponse {
        count: definitions.len(),
        definitions,
    }))
}
