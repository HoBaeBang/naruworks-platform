use std::sync::Arc;

use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

use naru_adapters::config::AppConfig;
use naru_adapters::identity::google::{HttpGoogleOidcClient, InMemoryOAuthTxStore};
use naru_adapters::persistence::account_repo::PgAccountRepository;
use naru_adapters::persistence::admin_repo::PgAdminRepository;
use naru_adapters::persistence::auth_repo::PgAuthRepository;
use naru_adapters::persistence::catalog_repo::PgCatalogRepository;
use naru_adapters::persistence::docs_repo::PgDocsRepository;
use naru_adapters::persistence::drive_repo::PgDriveRepository;
use naru_adapters::persistence::sharing_repo::PgSharingRepository;
use naru_adapters::persistence::{create_pg_pool, run_migrations};
use naru_adapters::storage::local::LocalObjectStore;
use naru_core::application::account_service::AccountService;
use naru_core::application::admin_service::AdminService;
use naru_core::application::auth_service::AuthService;
use naru_core::application::catalog_service::CatalogService;
use naru_core::application::drive_service::DriveService;
use naru_core::application::ports::SystemClock;
use naru_core::application::sharing_service::SharingService;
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

    let clock = Arc::new(SystemClock);
    let auth_repo = Arc::new(PgAuthRepository::new(pool.clone()));
    let account_repo = Arc::new(PgAccountRepository::new(pool.clone()));
    let catalog_repo = Arc::new(PgCatalogRepository::new(pool.clone()));
    let drive_repo = Arc::new(PgDriveRepository::new(pool.clone()));
    let sharing_repo = Arc::new(PgSharingRepository::new(pool.clone()));
    let admin_repo = Arc::new(PgAdminRepository::new(pool.clone()));
    let object_store = Arc::new(LocalObjectStore::new(config.storage_root.clone()));
    let google_oidc = Arc::new(HttpGoogleOidcClient::new(
        config.google_client_id.clone(),
        config.google_client_secret.clone(),
        config.google_redirect_uri(),
    ));
    let tx_store = Arc::new(InMemoryOAuthTxStore::new());

    let mut auth_service = AuthService::new(
        auth_repo,
        google_oidc,
        tx_store,
        clock.clone(),
        config.csrf_secret.clone(),
        config.admin_emails.clone(),
    );
    if let Some(owner) = std::env::var_os("NARU_PRIVATE_OWNER_EMAIL") {
        auth_service =
            auth_service.with_private_owner(owner.to_str().ok_or("소유자 설정 오류")?)?;
    }
    let auth_service = Arc::new(auth_service);
    let account_service = Arc::new(AccountService::new(account_repo, clock.clone()));
    let catalog_service = Arc::new(CatalogService::new(catalog_repo));
    let drive_service = Arc::new(DriveService::new(
        drive_repo,
        object_store.clone(),
        clock.clone(),
    ));
    let sharing_service = Arc::new(SharingService::new(
        sharing_repo,
        object_store.clone(),
        clock.clone(),
        config.csrf_secret.clone(),
    ));
    let docs_repo = Arc::new(PgDocsRepository::new(
        pool.clone(),
        clock.clone(),
        object_store,
    ));
    let admin_service = Arc::new(AdminService::new(admin_repo, clock));

    let app = build_router(AppState {
        db_pool: Some(pool),
        auth_service: Some(auth_service),
        account_service: Some(account_service),
        catalog_service: Some(catalog_service),
        drive_service: Some(drive_service),
        docs_repo: Some(docs_repo),
        sharing_service: Some(sharing_service),
        admin_service: Some(admin_service),
        cookie_secure: config.cookie_secure,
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
