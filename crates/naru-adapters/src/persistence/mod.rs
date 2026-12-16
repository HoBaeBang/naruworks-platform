pub mod account_repo;
pub mod admin_repo;
pub mod auth_repo;
pub mod catalog_repo;
pub mod docs_packages;
pub mod docs_repo;
pub use docs_repo::docs_repeat;
pub mod drive_repo;
pub mod drive_revisions;
pub mod expiry;
mod expiry_objects;
pub mod sharing_repo;
pub mod thumbnails;

use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

use naru_core::domain::error::DomainError;

pub async fn create_pg_pool(database_url: &str) -> Result<PgPool, DomainError> {
    PgPoolOptions::new()
        .max_connections(10)
        .connect(database_url)
        .await
        .map_err(|_| DomainError::Internal("PostgreSQL 연결에 실패했습니다.".to_string()))
}

pub async fn run_migrations(pool: &PgPool) -> Result<(), DomainError> {
    sqlx::migrate!("./migrations")
        .run(pool)
        .await
        .map_err(|e| DomainError::Internal(format!("DB 마이그레이션 적용 실패: {e}")))
}

pub async fn check_db_ready(pool: &PgPool) -> bool {
    sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(pool)
        .await
        .is_ok()
}
