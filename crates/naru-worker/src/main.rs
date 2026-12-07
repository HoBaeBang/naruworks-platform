use std::time::Duration;
use tracing_subscriber::EnvFilter;

use naru_adapters::config::AppConfig;
use naru_adapters::persistence::{check_db_ready, create_pg_pool};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let _ = dotenvy::dotenv();

    tracing_subscriber::fmt()
        .json()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let config = AppConfig::from_env()?;
    tracing::info!(?config, "starting naru-worker");

    let pool = create_pg_pool(&config.database_url).await?;
    let mut ticker = tokio::time::interval(Duration::from_secs(60));

    loop {
        tokio::select! {
            _ = ticker.tick() => {
                let db_ok = check_db_ready(&pool).await;
                tracing::info!(db_ready = db_ok, "naru-worker heartbeat");
            }
            _ = tokio::signal::ctrl_c() => {
                tracing::info!("shutdown signal received, stopping naru-worker");
                break;
            }
        }
    }

    Ok(())
}
