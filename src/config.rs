use std::{env, net::SocketAddr, path::PathBuf};

#[derive(Debug, Clone)]
pub struct Config {
    pub bind_addr: SocketAddr,
    pub database_url: String,
    pub blob_dir: PathBuf,
}

impl Config {
    pub fn from_env() -> Self {
        let bind_addr = env::var("KNOWLEDGE_ENGINE_BIND")
            .unwrap_or_else(|_| "127.0.0.1:8080".to_string())
            .parse()
            .expect("KNOWLEDGE_ENGINE_BIND must be a valid socket address");

        let database_url = env::var("DATABASE_URL")
            .unwrap_or_else(|_| "sqlite://data/knowledge_engine.sqlite".to_string());

        let blob_dir = env::var("BLOB_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("data/blobs"));

        Self {
            bind_addr,
            database_url,
            blob_dir,
        }
    }
}
