use super::*;
use serde_json::json;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use std::str::FromStr;

async fn migrated_pool() -> SqlitePool {
    let options = SqliteConnectOptions::from_str("sqlite::memory:")
        .unwrap()
        .foreign_keys(true);
    // One shared in-memory connection so the schema and data persist across queries.
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .unwrap();
    sqlx::migrate!("./migrations").run(&pool).await.unwrap();
    pool
}

async fn insert_node(pool: &SqlitePool, id: &str) {
    sqlx::query(
        r#"
        INSERT INTO nodes
          (id, node_kind, definition_id, definition_version, source_type, title,
           extraction_status, created_at, updated_at)
        VALUES (?, 'file', 'plain_text', 1, 'local', ?, 'pending', datetime('now'), datetime('now'))
        "#,
    )
    .bind(id)
    .bind(id)
    .execute(pool)
    .await
    .unwrap();
}

async fn insert_topic_facet(pool: &SqlitePool, id: &str, value: &str) {
    sqlx::query(
        "INSERT INTO facets (id, dimension, value, created_by, created_at) VALUES (?, 'topic', ?, 'user', datetime('now'))",
    )
    .bind(id)
    .bind(value)
    .execute(pool)
    .await
    .unwrap();
}

async fn facet_count(pool: &SqlitePool, node_id: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM node_facets WHERE node_id = ?")
        .bind(node_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn edge_count(pool: &SqlitePool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM edges")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn add_facet_then_undo_round_trips() {
    let pool = migrated_pool().await;
    insert_node(&pool, "n1").await;
    insert_topic_facet(&pool, "facet_topic_data", "data").await;

    let receipt = apply_operation_bundle(
        &pool,
        "user",
        vec![Operation::AddFacet {
            node_id: "n1".into(),
            facet_id: "facet_topic_data".into(),
        }],
    )
    .await
    .unwrap();

    assert_eq!(receipt.status, "applied");
    assert_eq!(receipt.risk_level, "normal");
    assert_eq!(receipt.applied_changes, 1);
    assert_eq!(facet_count(&pool, "n1").await, 1);

    let undo = undo_operation_bundle(&pool, &receipt.bundle_id)
        .await
        .unwrap();
    assert_eq!(undo.status, "reverted");
    assert_eq!(facet_count(&pool, "n1").await, 0);
}

#[tokio::test]
async fn add_facet_is_idempotent_and_records_no_inverse() {
    let pool = migrated_pool().await;
    insert_node(&pool, "n1").await;
    insert_topic_facet(&pool, "facet_topic_data", "data").await;

    apply_operation_bundle(
        &pool,
        "user",
        vec![Operation::AddFacet {
            node_id: "n1".into(),
            facet_id: "facet_topic_data".into(),
        }],
    )
    .await
    .unwrap();

    let second = apply_operation_bundle(
        &pool,
        "user",
        vec![Operation::AddFacet {
            node_id: "n1".into(),
            facet_id: "facet_topic_data".into(),
        }],
    )
    .await
    .unwrap();

    assert_eq!(second.applied_changes, 0, "already present is a no-op");
    assert_eq!(facet_count(&pool, "n1").await, 1);
}

#[tokio::test]
async fn single_dimension_facet_conflict_is_rejected() {
    let pool = migrated_pool().await;
    insert_node(&pool, "n1").await;

    // format is a single-cardinality dimension; text and pdf both live in it.
    apply_operation_bundle(
        &pool,
        "user",
        vec![Operation::AddFacet {
            node_id: "n1".into(),
            facet_id: "facet_format_text".into(),
        }],
    )
    .await
    .unwrap();

    let result = apply_operation_bundle(
        &pool,
        "user",
        vec![Operation::AddFacet {
            node_id: "n1".into(),
            facet_id: "facet_format_pdf".into(),
        }],
    )
    .await;

    assert!(matches!(
        result,
        Err(OpsError::FacetDimensionConflict { .. })
    ));
    assert_eq!(facet_count(&pool, "n1").await, 1);
}

#[tokio::test]
async fn create_edge_then_undo_round_trips() {
    let pool = migrated_pool().await;
    insert_node(&pool, "a").await;
    insert_node(&pool, "b").await;

    let receipt = apply_operation_bundle(
        &pool,
        "user",
        vec![Operation::CreateEdge {
            from_node_id: "a".into(),
            to_node_id: "b".into(),
            edge_type: "RELATED".into(),
            metadata: json!({}),
            edge_id: None,
        }],
    )
    .await
    .unwrap();

    assert_eq!(edge_count(&pool).await, 1);

    undo_operation_bundle(&pool, &receipt.bundle_id)
        .await
        .unwrap();
    assert_eq!(edge_count(&pool).await, 0);
}

#[tokio::test]
async fn edge_type_not_allowed_by_definition_is_rejected() {
    let pool = migrated_pool().await;
    insert_node(&pool, "a").await;
    insert_node(&pool, "b").await;

    // plain_text allows RELATED/LOCATED_IN/DERIVED_FROM but not CITES.
    let result = apply_operation_bundle(
        &pool,
        "user",
        vec![Operation::CreateEdge {
            from_node_id: "a".into(),
            to_node_id: "b".into(),
            edge_type: "CITES".into(),
            metadata: json!({}),
            edge_id: None,
        }],
    )
    .await;

    assert!(matches!(result, Err(OpsError::EdgeTypeNotAllowed { .. })));
    assert_eq!(edge_count(&pool).await, 0);
}

#[tokio::test]
async fn acyclic_edge_cycle_is_rejected() {
    let pool = migrated_pool().await;
    insert_node(&pool, "a").await;
    insert_node(&pool, "b").await;

    // LOCATED_IN is acyclic. a -> b is fine.
    apply_operation_bundle(
        &pool,
        "user",
        vec![Operation::CreateEdge {
            from_node_id: "a".into(),
            to_node_id: "b".into(),
            edge_type: "LOCATED_IN".into(),
            metadata: json!({}),
            edge_id: None,
        }],
    )
    .await
    .unwrap();

    // b -> a would close a cycle and must be rejected.
    let result = apply_operation_bundle(
        &pool,
        "user",
        vec![Operation::CreateEdge {
            from_node_id: "b".into(),
            to_node_id: "a".into(),
            edge_type: "LOCATED_IN".into(),
            metadata: json!({}),
            edge_id: None,
        }],
    )
    .await;

    assert!(matches!(result, Err(OpsError::WouldCreateCycle { .. })));
    assert_eq!(edge_count(&pool).await, 1);
}

#[tokio::test]
async fn invalid_operation_rolls_back_the_whole_bundle() {
    let pool = migrated_pool().await;
    insert_node(&pool, "n1").await;
    insert_topic_facet(&pool, "facet_topic_data", "data").await;

    // First op is valid, second references a missing facet — nothing should persist.
    let result = apply_operation_bundle(
        &pool,
        "user",
        vec![
            Operation::AddFacet {
                node_id: "n1".into(),
                facet_id: "facet_topic_data".into(),
            },
            Operation::AddFacet {
                node_id: "n1".into(),
                facet_id: "facet_does_not_exist".into(),
            },
        ],
    )
    .await;

    assert!(matches!(result, Err(OpsError::FacetNotFound(_))));
    assert_eq!(facet_count(&pool, "n1").await, 0, "bundle rolled back");
}

#[tokio::test]
async fn applied_bundle_appears_in_history() {
    let pool = migrated_pool().await;
    insert_node(&pool, "a").await;
    insert_node(&pool, "b").await;

    apply_operation_bundle(
        &pool,
        "ai",
        vec![Operation::CreateEdge {
            from_node_id: "a".into(),
            to_node_id: "b".into(),
            edge_type: "RELATED".into(),
            metadata: json!({"note": "from a test"}),
            edge_id: None,
        }],
    )
    .await
    .unwrap();

    let bundles = list_bundles(&pool, 10).await.unwrap();
    assert_eq!(bundles.len(), 1);
    assert_eq!(bundles[0].actor, "ai");
    assert_eq!(bundles[0].status, "applied");
    assert_eq!(bundles[0].operations[0]["op"], "create_edge");

    let change_log_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM change_log")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(change_log_count, 1);
}

#[tokio::test]
async fn empty_bundle_and_bad_actor_are_rejected() {
    let pool = migrated_pool().await;

    assert!(matches!(
        apply_operation_bundle(&pool, "user", vec![]).await,
        Err(OpsError::EmptyBundle)
    ));

    insert_node(&pool, "n1").await;
    insert_topic_facet(&pool, "facet_topic_data", "data").await;
    assert!(matches!(
        apply_operation_bundle(
            &pool,
            "robot",
            vec![Operation::AddFacet {
                node_id: "n1".into(),
                facet_id: "facet_topic_data".into()
            }]
        )
        .await,
        Err(OpsError::InvalidActor(_))
    ));
}

#[tokio::test]
async fn undo_twice_is_rejected() {
    let pool = migrated_pool().await;
    insert_node(&pool, "n1").await;
    insert_topic_facet(&pool, "facet_topic_data", "data").await;

    let receipt = apply_operation_bundle(
        &pool,
        "user",
        vec![Operation::AddFacet {
            node_id: "n1".into(),
            facet_id: "facet_topic_data".into(),
        }],
    )
    .await
    .unwrap();

    undo_operation_bundle(&pool, &receipt.bundle_id)
        .await
        .unwrap();
    let second = undo_operation_bundle(&pool, &receipt.bundle_id).await;
    assert!(matches!(second, Err(OpsError::BundleNotApplied(_))));
}
