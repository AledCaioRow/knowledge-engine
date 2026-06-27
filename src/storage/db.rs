use crate::{config::Config, error::AppError};
use sqlx::{
    SqlitePool,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions},
};
use std::{path::Path, str::FromStr};

pub async fn init_db(config: &Config) -> Result<SqlitePool, AppError> {
    ensure_sqlite_parent_dir(&config.database_url)?;

    let options = SqliteConnectOptions::from_str(&config.database_url)
        .map_err(|error| AppError::Internal(format!("invalid DATABASE_URL: {error}")))?
        .create_if_missing(true)
        .foreign_keys(true)
        .journal_mode(SqliteJournalMode::Wal);

    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .connect_with(options)
        .await
        .map_err(|error| AppError::Internal(format!("failed to connect to SQLite: {error}")))?;

    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .map_err(|error| {
            AppError::Internal(format!("failed to run database migrations: {error}"))
        })?;

    Ok(pool)
}

fn ensure_sqlite_parent_dir(database_url: &str) -> Result<(), AppError> {
    let Some(path) = database_url.strip_prefix("sqlite://") else {
        return Ok(());
    };

    let Some(parent) = Path::new(path).parent() else {
        return Ok(());
    };

    if parent.as_os_str().is_empty() {
        return Ok(());
    }

    std::fs::create_dir_all(parent).map_err(|error| {
        AppError::Internal(format!(
            "failed to create SQLite parent directory {}: {error}",
            parent.display()
        ))
    })
}
