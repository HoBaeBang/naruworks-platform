use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

use naru_adapters::config::AppConfig;
use naru_adapters::persistence::{create_pg_pool, run_migrations};
use naru_http::{AppState, build_router};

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
    tracing::info!(?config, "starting naru-api");

    let pool = create_pg_pool(&config.database_url).await?;
    run_migrations(&pool).await?;

    let app = build_router(AppState {
        db_pool: Some(pool),
    });

    let listener = TcpListener::bind(config.bind_addr).await?;
    tracing::info!(addr = %config.bind_addr, "naru-api listening");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    Ok(())
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
    tracing::info!("shutdown signal received, draining naru-api");
}
