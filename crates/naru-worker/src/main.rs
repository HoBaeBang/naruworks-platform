use std::time::Duration;
use tracing_subscriber::EnvFilter;

use naru_adapters::persistence::{check_db_ready, create_pg_pool};
use naru_adapters::{
    config::AppConfig,
    persistence::{docs_packages, expiry},
    storage::local::LocalObjectStore,
};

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
    let store = LocalObjectStore::new(config.storage_root.clone());
    let sweep_pool = pool.clone();
    tokio::spawn(async move {
        let mut hourly = tokio::time::interval(Duration::from_secs(3600));
        hourly.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            hourly.tick().await;
            if expiry::sweep(&sweep_pool, chrono::Utc::now())
                .await
                .is_err()
            {
                tracing::warn!("휴지통·탈퇴 만료 처리를 다음 주기에 재시도합니다.");
            }
        }
    });
    let mut packages = tokio::time::interval(Duration::from_secs(10));
    packages.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut ticker = tokio::time::interval(Duration::from_secs(60));

    loop {
        tokio::select! {
            _ = packages.tick() => {
                if docs_packages::tick(&pool,&store).await.is_err(){
                    tracing::warn!("나루닥스 복원 파일 작업을 다음 주기에 재시도합니다.");
                }
            }
            _ = ticker.tick() => {
                if expiry::cleanup(&pool,&store).await.is_err(){
                    tracing::warn!("만료 객체 회수를 다음 주기에 재시도합니다.");
                }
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
