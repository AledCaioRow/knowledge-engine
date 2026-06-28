use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Serialize;
use serde_json::Value;

use crate::{
    ops::OpsError,
    storage::{
        blob_store::BlobStoreError,
        repositories::{
            blob_repo::BlobRepoError, definition_repo::DefinitionRepoError,
            edge_repo::EdgeRepoError, facet_repo::FacetRepoError, node_repo::NodeRepoError,
        },
    },
};

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("bad request: {0}")]
    BadRequest(String),

    #[error("not found: {0}")]
    NotFound(String),

    #[error("unprocessable entity: {message}")]
    Unprocessable {
        message: String,
        details: Option<Value>,
    },

    #[error("internal error: {0}")]
    Internal(String),
}

impl AppError {
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::NotFound(message.into())
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::Internal(message.into())
    }
}

#[derive(Debug, Serialize)]
pub struct ErrorResponse {
    pub error: ErrorBody,
}

#[derive(Debug, Serialize)]
pub struct ErrorBody {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<Value>,
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, code, message, hint, details) = match self {
            AppError::BadRequest(message) => (
                StatusCode::BAD_REQUEST,
                "bad_request".to_string(),
                message,
                None,
                None,
            ),
            AppError::NotFound(message) => (
                StatusCode::NOT_FOUND,
                "not_found".to_string(),
                message,
                None,
                None,
            ),
            AppError::Unprocessable { message, details } => (
                StatusCode::UNPROCESSABLE_ENTITY,
                "unprocessable_entity".to_string(),
                message,
                None,
                details,
            ),
            AppError::Internal(message) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error".to_string(),
                message,
                Some("Check the server logs.".to_string()),
                None,
            ),
        };

        let body = ErrorResponse {
            error: ErrorBody {
                code,
                message,
                hint,
                details,
            },
        };

        (status, Json(body)).into_response()
    }
}

// Repository/store errors collapse to internal failures by default. Handlers are
// responsible for turning an expected "absent" result (Option::None) into a NotFound,
// because the repositories model absence as None rather than an error.
impl From<NodeRepoError> for AppError {
    fn from(error: NodeRepoError) -> Self {
        AppError::Internal(format!("node repository error: {error}"))
    }
}

impl From<FacetRepoError> for AppError {
    fn from(error: FacetRepoError) -> Self {
        AppError::Internal(format!("facet repository error: {error}"))
    }
}

impl From<DefinitionRepoError> for AppError {
    fn from(error: DefinitionRepoError) -> Self {
        AppError::Internal(format!("definition repository error: {error}"))
    }
}

impl From<BlobRepoError> for AppError {
    fn from(error: BlobRepoError) -> Self {
        AppError::Internal(format!("blob repository error: {error}"))
    }
}

impl From<BlobStoreError> for AppError {
    fn from(error: BlobStoreError) -> Self {
        AppError::Internal(format!("blob store error: {error}"))
    }
}

impl From<EdgeRepoError> for AppError {
    fn from(error: EdgeRepoError) -> Self {
        AppError::Internal(format!("edge repository error: {error}"))
    }
}

impl From<OpsError> for AppError {
    fn from(error: OpsError) -> Self {
        match error {
            // Things the caller referenced that don't exist.
            OpsError::NodeNotFound(_)
            | OpsError::FacetNotFound(_)
            | OpsError::EdgeNotFound(_)
            | OpsError::EdgeTypeNotFound(_)
            | OpsError::BundleNotFound(_) => AppError::NotFound(error.to_string()),

            // Malformed requests.
            OpsError::EmptyBundle | OpsError::InvalidActor(_) => {
                AppError::BadRequest(error.to_string())
            }

            // Well-formed but not applicable to the current graph state.
            OpsError::EdgeTypeNotAllowed { .. }
            | OpsError::EdgeAlreadyExists { .. }
            | OpsError::FacetDimensionConflict { .. }
            | OpsError::WouldCreateCycle { .. }
            | OpsError::BundleNotApplied(_) => AppError::Unprocessable {
                message: error.to_string(),
                details: None,
            },

            OpsError::Database(_) | OpsError::Serialize(_) => AppError::Internal(error.to_string()),
        }
    }
}
