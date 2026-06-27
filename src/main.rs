use knowledge_engine::{
    api::{self, state::AppState},
    config::Config,
    storage::{blob_store::LocalBlobStore, db::init_db},
};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt::init();

    let config = Config::from_env();

    tracing::info!("starting knowledge-engine");
    tracing::info!("binding to {}", config.bind_addr);
    tracing::info!("database url: {}", config.database_url);
    tracing::info!("blob dir: {}", config.blob_dir.display());

    let db_pool = init_db(&config).await?;
    tracing::info!("database connected and migrations applied");

    let blob_store = LocalBlobStore::new(config.blob_dir.clone());

    let state = AppState {
        db_pool,
        blob_store,
    };

    let app = api::router(state);

    let listener = tokio::net::TcpListener::bind(config.bind_addr).await?;
    axum::serve(listener, app).await?;

    Ok(())
}
