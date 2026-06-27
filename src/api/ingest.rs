use axum::{
    Json,
    extract::{Multipart, State},
};
use serde::Serialize;
use serde_json::json;
use std::{collections::BTreeMap, path::Path};
use ulid::Ulid;

use crate::{
    api::state::AppState,
    engine::definitions::{compute_effective_schema, validate_metadata_against_definition},
    error::AppError,
    model::{
        definition::DefinitionKey,
        facet::FacetApplyMode,
        node::{ExtractionStatus, NewNode, Node, NodeKind, SourceType},
    },
    storage::repositories::{
        blob_repo::BlobRepository, definition_repo::DefinitionRepository,
        facet_repo::FacetRepository, node_repo::NodeRepository,
    },
};

#[derive(Debug, Serialize)]
pub struct IngestResponse {
    pub node: Node,
}

pub async fn ingest_file(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> Result<Json<IngestResponse>, AppError> {
    let mut file_name: Option<String> = None;
    let mut bytes: Option<Vec<u8>> = None;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|error| AppError::BadRequest(format!("invalid multipart form: {error}")))?
    {
        if field.name() == Some("file") {
            file_name = field.file_name().map(|name| name.to_string());

            let file_bytes = field.bytes().await.map_err(|error| {
                AppError::BadRequest(format!("failed to read uploaded file: {error}"))
            })?;

            bytes = Some(file_bytes.to_vec());
            break;
        }
    }

    let file_name = file_name.unwrap_or_else(|| "uploaded_file".to_string());

    let bytes = bytes
        .ok_or_else(|| AppError::BadRequest("expected multipart field named 'file'".to_string()))?;

    let mime = mime_guess::from_path(&file_name)
        .first()
        .map(|mime| mime.essence_str().to_string())
        .unwrap_or_else(|| "application/octet-stream".to_string());

    let definition_key = resolve_definition_for_file(&file_name, &mime);

    let definition_repo = DefinitionRepository::new(state.db_pool.clone());
    let blob_repo = BlobRepository::new(state.db_pool.clone());
    let node_repo = NodeRepository::new(state.db_pool.clone());
    let facet_repo = FacetRepository::new(state.db_pool.clone());

    let definitions = definition_repo
        .list_definitions()
        .await
        .map_err(|error| AppError::Internal(format!("failed to load definitions: {error}")))?;

    let definition_map = definitions
        .iter()
        .cloned()
        .map(|definition| (definition.key.clone(), definition))
        .collect::<BTreeMap<_, _>>();

    let definition = definition_map
        .get(&definition_key)
        .ok_or_else(|| AppError::Internal(format!("definition not found: {definition_key}")))?;

    let effective_schema =
        compute_effective_schema(&definition_key, &definition_map).map_err(|error| {
            AppError::Internal(format!("failed to compute effective schema: {error}"))
        })?;

    let stored_blob = state
        .blob_store
        .put_bytes(&bytes)
        .map_err(|error| AppError::Internal(format!("failed to store blob: {error}")))?;

    blob_repo
        .upsert_blob(&stored_blob, Some(&mime))
        .await
        .map_err(|error| AppError::Internal(format!("failed to record blob: {error}")))?;

    let extraction = extract_for_definition(definition.extraction_strategy.as_deref(), &bytes);

    let mut metadata = json!({
        "original_filename": file_name,
        "byte_size": bytes.len() as i64,
        "mime": mime
    });

    if let Some(extracted_text) = &extraction.extracted_text {
        metadata["extracted_text"] = json!(extracted_text);
    }

    let validation_report = validate_metadata_against_definition(&metadata, &effective_schema);

    if !validation_report.is_valid() {
        return Err(AppError::Unprocessable {
            message: "metadata failed validation against the node definition".to_string(),
            details: Some(json!({
                "hard_errors": validation_report.hard_errors,
                "amber_warnings": validation_report.amber_warnings,
            })),
        });
    }

    let node_id = Ulid::new().to_string();

    let new_node = NewNode {
        id: node_id,
        node_kind: NodeKind::File,
        definition_id: definition.key.id.clone(),
        definition_version: definition.key.version,
        source_type: SourceType::Local,
        title: title_from_filename(&file_name),
        content_hash: Some(stored_blob.content_hash),
        uri: None,
        connector: None,
        mime: Some(mime),
        schema_overlay: json!({
            "unrecognised_metadata_fields": validation_report.amber_warnings
        }),
        metadata,
        extraction_status: extraction.status,
        extraction_strategy: definition.extraction_strategy.clone(),
        extracted_text: extraction.extracted_text,
        extraction_error: extraction.error,
        retry_count: 0,
        last_retried_at: None,
        extracted_at: extraction.extracted_at,
        extract_signature: None,
    };

    let node = node_repo
        .insert_node(&new_node)
        .await
        .map_err(|error| AppError::Internal(format!("failed to create node: {error}")))?;

    for default_facet in &definition.default_facets {
        let facet = facet_repo
            .get_facet_by_dimension_value(&default_facet.dimension, &default_facet.value)
            .await
            .map_err(|error| AppError::Internal(format!("failed to load default facet: {error}")))?
            .ok_or_else(|| {
                AppError::Internal(format!(
                    "default facet not found: {}:{}",
                    default_facet.dimension, default_facet.value
                ))
            })?;

        facet_repo
            .apply_facet(
                &node.id,
                &facet.id,
                "definition",
                None,
                FacetApplyMode::AddOnly,
            )
            .await
            .map_err(|error| {
                AppError::Internal(format!("failed to apply default facet: {error}"))
            })?;
    }

    Ok(Json(IngestResponse { node }))
}

struct ExtractionOutcome {
    status: ExtractionStatus,
    extracted_text: Option<String>,
    error: Option<String>,
    extracted_at: Option<String>,
}

fn extract_for_definition(strategy: Option<&str>, bytes: &[u8]) -> ExtractionOutcome {
    match strategy {
        Some("plain_text") => match String::from_utf8(bytes.to_vec()) {
            Ok(text) => ExtractionOutcome {
                status: ExtractionStatus::Completed,
                extracted_text: Some(text),
                error: None,
                extracted_at: Some(now_rfc3339()),
            },
            Err(error) => ExtractionOutcome {
                status: ExtractionStatus::Failed,
                extracted_text: None,
                error: Some(format!("plain text extraction failed: {error}")),
                extracted_at: None,
            },
        },
        None => ExtractionOutcome {
            status: ExtractionStatus::Unsupported,
            extracted_text: None,
            error: Some("extraction is not implemented for this file type".to_string()),
            extracted_at: None,
        },
        Some(other) => ExtractionOutcome {
            status: ExtractionStatus::Unsupported,
            extracted_text: None,
            error: Some(format!("extraction strategy is not implemented: {other}")),
            extracted_at: None,
        },
    }
}

fn now_rfc3339() -> String {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_else(|_| "unknown".to_string())
}

fn resolve_definition_for_file(file_name: &str, mime: &str) -> DefinitionKey {
    let lower_name = file_name.to_lowercase();

    if mime == "text/plain" || lower_name.ends_with(".txt") {
        DefinitionKey::new("plain_text", 1)
    } else if mime == "application/pdf" || lower_name.ends_with(".pdf") {
        DefinitionKey::new("generic_pdf", 1)
    } else if mime.starts_with("image/") {
        DefinitionKey::new("generic_image", 1)
    } else {
        DefinitionKey::new("generic_file", 1)
    }
}

fn title_from_filename(file_name: &str) -> String {
    Path::new(file_name)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .unwrap_or(file_name)
        .to_string()
}
