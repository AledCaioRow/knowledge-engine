use knowledge_engine::{api, config::Config, storage::db::init_db};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt::init();

    let config = Config::from_env();

    tracing::info!("starting knowledge-engine");
    tracing::info!("binding to {}", config.bind_addr);
    tracing::info!("database url: {}", config.database_url);
    tracing::info!("blob dir: {}", config.blob_dir.display());

    let _db_pool = init_db(&config).await?;
    tracing::info!("database connected and migrations applied");

    let app = api::router();

    let listener = tokio::net::TcpListener::bind(config.bind_addr).await?;
    axum::serve(listener, app).await?;

    Ok(())
}
