//! End-to-end HTTP tests for the read API that a UI is built against.
//!
//! These run the REAL migration (`migrations/0001_core.sql`) against a throwaway SQLite
//! file and drive the actual axum router, so they also guard against schema drift between
//! the production migration and the running endpoints.

use std::str::FromStr;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use knowledge_engine::{api, api::state::AppState, storage::blob_store::LocalBlobStore};
use serde_json::Value;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use tower::ServiceExt;
use ulid::Ulid;

struct TestEnv {
    app: Router,
    dir: std::path::PathBuf,
}

impl Drop for TestEnv {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

async fn setup() -> TestEnv {
    let dir = std::env::temp_dir().join(format!("ke-read-api-{}", Ulid::new()));
    std::fs::create_dir_all(&dir).unwrap();

    let db_url = format!("sqlite://{}/test.db", dir.display());
    let options = SqliteConnectOptions::from_str(&db_url)
        .unwrap()
        .create_if_missing(true)
        .foreign_keys(true);

    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .connect_with(options)
        .await
        .unwrap();

    sqlx::migrate!("./migrations").run(&pool).await.unwrap();

    let blob_store = LocalBlobStore::new(dir.join("blobs"));
    let state = AppState {
        db_pool: pool,
        blob_store,
    };

    TestEnv {
        app: api::router(state),
        dir,
    }
}

fn multipart_body(filename: &str, content_type: &str, bytes: &[u8]) -> (String, Vec<u8>) {
    let boundary = format!("----keboundary{}", Ulid::new());
    let mut body = Vec::new();
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!("Content-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\n")
            .as_bytes(),
    );
    body.extend_from_slice(format!("Content-Type: {content_type}\r\n\r\n").as_bytes());
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (boundary, body)
}

async fn json(app: &Router, method: &str, uri: &str) -> (StatusCode, Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(uri)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, value)
}

async fn ingest(app: &Router, filename: &str, content_type: &str, bytes: &[u8]) -> Value {
    let (boundary, body) = multipart_body(filename, content_type, bytes);
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/ingest")
                .header(
                    "content-type",
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK, "ingest should succeed");
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn ingest_then_read_full_round_trip() {
    let env = setup().await;
    let app = &env.app;

    // --- Ingest a real text file. Extraction must be honest and real. ---
    let ingested = ingest(app, "hello.txt", "text/plain", b"hello knowledge engine").await;
    let node_id = ingested["node"]["id"].as_str().unwrap().to_string();

    assert_eq!(ingested["node"]["extraction_status"], "Completed");
    assert_eq!(ingested["node"]["extracted_text"], "hello knowledge engine");
    assert_eq!(ingested["node"]["definition_id"], "plain_text");

    // --- GET /nodes lists it. ---
    let (status, body) = json(app, "GET", "/nodes").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["count"], 1);
    assert_eq!(body["nodes"][0]["id"], node_id);

    // --- GET /nodes/:id returns the node plus its default facets. ---
    let (status, body) = json(app, "GET", &format!("/nodes/{node_id}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["node"]["id"], node_id);
    let facets = body["facets"].as_array().unwrap();
    let pairs: Vec<(String, String)> = facets
        .iter()
        .map(|f| {
            (
                f["dimension"].as_str().unwrap().to_string(),
                f["value"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert!(pairs.contains(&("source".to_string(), "local".to_string())));
    assert!(pairs.contains(&("format".to_string(), "text".to_string())));

    // --- GET /nodes/:id/content streams the original bytes back. ---
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/nodes/{node_id}/content"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get("content-type")
            .unwrap()
            .to_str()
            .unwrap(),
        "text/plain"
    );
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    assert_eq!(&bytes[..], b"hello knowledge engine");

    // --- Faceted route: format -> text finds it; format -> pdf does not. ---
    let (_, body) = json(app, "GET", "/nodes?dimension=format&value=text").await;
    assert_eq!(body["count"], 1);
    assert_eq!(body["route"]["value"], "text");

    let (_, body) = json(app, "GET", "/nodes?dimension=format&value=pdf").await;
    assert_eq!(body["count"], 0);

    // --- Navigator tree exposes dimensions, values, and live counts. ---
    let (status, body) = json(app, "GET", "/navigator").await;
    assert_eq!(status, StatusCode::OK);
    let dimensions = body["dimensions"].as_array().unwrap();
    let format_dim = dimensions
        .iter()
        .find(|d| d["name"] == "format")
        .expect("format dimension present");
    let text_facet = format_dim["facets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["value"] == "text")
        .expect("text facet present");
    assert_eq!(text_facet["node_count"], 1);

    // --- Definitions are listable for a UI's type picker. ---
    let (status, body) = json(app, "GET", "/definitions").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["count"], 4);
}

#[tokio::test]
async fn unsupported_extraction_is_honest_not_faked() {
    let env = setup().await;
    let app = &env.app;

    let ingested = ingest(app, "scan.pdf", "application/pdf", b"%PDF-1.4 not real").await;

    assert_eq!(ingested["node"]["definition_id"], "generic_pdf");
    assert_eq!(ingested["node"]["extraction_status"], "Unsupported");
    assert!(ingested["node"]["extracted_text"].is_null());
    assert!(
        ingested["node"]["extraction_error"]
            .as_str()
            .unwrap()
            .contains("not implemented")
    );
}

#[tokio::test]
async fn missing_node_returns_404() {
    let env = setup().await;
    let (status, body) = json(&env.app, "GET", "/nodes/does-not-exist").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"]["code"], "not_found");
}

#[tokio::test]
async fn partial_route_query_is_rejected() {
    let env = setup().await;
    let (status, _) = json(&env.app, "GET", "/nodes?dimension=format").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}
