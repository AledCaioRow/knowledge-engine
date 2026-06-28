//! End-to-end HTTP tests for the mutation surface: operation bundles, edges, the Links
//! View, facet tagging, and undo. Runs the real migration and drives the real router.

use std::str::FromStr;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use knowledge_engine::{api, api::state::AppState, storage::blob_store::LocalBlobStore};
use serde_json::{Value, json};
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
    let dir = std::env::temp_dir().join(format!("ke-write-api-{}", Ulid::new()));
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

    let state = AppState {
        db_pool: pool,
        blob_store: LocalBlobStore::new(dir.join("blobs")),
    };
    TestEnv {
        app: api::router(state),
        dir,
    }
}

async fn send(app: &Router, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let request = match body {
        Some(value) => Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_vec(&value).unwrap()))
            .unwrap(),
        None => Request::builder()
            .method(method)
            .uri(uri)
            .body(Body::empty())
            .unwrap(),
    };

    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, value)
}

async fn ingest_text(app: &Router, filename: &str, content: &[u8]) -> String {
    let boundary = format!("----b{}", Ulid::new());
    let mut body = Vec::new();
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!("Content-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\n")
            .as_bytes(),
    );
    body.extend_from_slice(b"Content-Type: text/plain\r\n\r\n");
    body.extend_from_slice(content);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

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
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    value["node"]["id"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn create_edge_shows_in_links_and_undo_removes_it() {
    let env = setup().await;
    let app = &env.app;

    let a = ingest_text(app, "a.txt", b"alpha").await;
    let b = ingest_text(app, "b.txt", b"beta").await;

    // Create a RELATED edge a -> b via the convenience endpoint.
    let (status, body) = send(
        app,
        "POST",
        &format!("/nodes/{a}/edges"),
        Some(json!({ "to_node_id": b, "edge_type": "RELATED" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["receipt"]["status"], "applied");
    let bundle_id = body["receipt"]["bundle_id"].as_str().unwrap().to_string();

    // a's Links View shows it as outgoing; b's shows it as incoming.
    let (_, a_links) = send(app, "GET", &format!("/nodes/{a}/links"), None).await;
    assert_eq!(a_links["outgoing"][0]["edge_type"], "RELATED");
    assert_eq!(a_links["outgoing"][0]["neighbour_id"], b);
    assert_eq!(a_links["outgoing"][0]["neighbour_title"], "b");

    let (_, b_links) = send(app, "GET", &format!("/nodes/{b}/links"), None).await;
    assert_eq!(b_links["incoming"][0]["neighbour_id"], a);

    // Undo the bundle: the edge disappears from both views.
    let (status, undo) = send(app, "POST", &format!("/operations/{bundle_id}/undo"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(undo["status"], "reverted");

    let (_, a_links) = send(app, "GET", &format!("/nodes/{a}/links"), None).await;
    assert!(a_links["outgoing"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn disallowed_edge_type_is_rejected() {
    let env = setup().await;
    let app = &env.app;

    let a = ingest_text(app, "a.txt", b"alpha").await;
    let b = ingest_text(app, "b.txt", b"beta").await;

    // plain_text does not allow CITES.
    let (status, body) = send(
        app,
        "POST",
        &format!("/nodes/{a}/edges"),
        Some(json!({ "to_node_id": b, "edge_type": "CITES" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "unprocessable_entity");
}

#[tokio::test]
async fn remove_facet_then_undo_restores_it() {
    let env = setup().await;
    let app = &env.app;

    let a = ingest_text(app, "a.txt", b"alpha").await;

    // The text node was tagged format:text by its definition. Remove it.
    let (status, body) = send(
        app,
        "DELETE",
        &format!("/nodes/{a}/facets/facet_format_text"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let bundle_id = body["receipt"]["bundle_id"].as_str().unwrap().to_string();
    let has_text = body["facets"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f["value"] == "text");
    assert!(!has_text, "format:text should be gone");

    // Undo restores it.
    let (status, _) = send(app, "POST", &format!("/operations/{bundle_id}/undo"), None).await;
    assert_eq!(status, StatusCode::OK);

    let (_, detail) = send(app, "GET", &format!("/nodes/{a}"), None).await;
    let has_text = detail["facets"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f["value"] == "text");
    assert!(has_text, "format:text restored by undo");
}

#[tokio::test]
async fn canonical_operations_endpoint_applies_and_lists_history() {
    let env = setup().await;
    let app = &env.app;

    let a = ingest_text(app, "a.txt", b"alpha").await;
    let b = ingest_text(app, "b.txt", b"beta").await;

    // Apply a two-edge bundle through the canonical endpoint.
    let (status, receipt) = send(
        app,
        "POST",
        "/operations",
        Some(json!({
            "actor": "ai",
            "operations": [
                { "op": "create_edge", "from_node_id": a, "to_node_id": b, "edge_type": "RELATED" },
                { "op": "create_edge", "from_node_id": a, "to_node_id": b, "edge_type": "DERIVED_FROM" }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(receipt["operation_count"], 2);
    assert_eq!(receipt["applied_changes"], 2);

    // History lists the bundle.
    let (status, history) = send(app, "GET", "/operations", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(history["count"], 1);
    assert_eq!(history["bundles"][0]["actor"], "ai");
    assert_eq!(history["bundles"][0]["status"], "applied");

    // Both edges are present on a.
    let (_, links) = send(app, "GET", &format!("/nodes/{a}/links"), None).await;
    assert_eq!(links["outgoing"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn empty_bundle_is_rejected() {
    let env = setup().await;
    let (status, body) = send(
        &env.app,
        "POST",
        "/operations",
        Some(json!({ "operations": [] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], "bad_request");
}
