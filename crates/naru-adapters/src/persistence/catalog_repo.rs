use async_trait::async_trait;
use sqlx::{PgPool, Row, postgres::PgRow};
use uuid::Uuid;

use naru_core::application::ports::CatalogRepository;
use naru_core::domain::catalog::{Category, ServiceItem};
use naru_core::domain::error::DomainError;

const REVISION: &str = "SELECT revision FROM catalog_revision";

fn failed(_: sqlx::Error) -> DomainError {
    DomainError::Internal("카탈로그 조회 실패".into())
}

pub struct PgCatalogRepository {
    pool: PgPool,
}

impl PgCatalogRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    // 빈 목록도 버전이 있어야 한다. 조회 사이에 변경이 커밋돼도 같은 스냅샷을 읽는다.
    async fn snapshot(&self, sql: &str) -> Result<(Uuid, Vec<PgRow>), DomainError> {
        let mut tx = self
            .pool
            .begin_with("BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .await
            .map_err(failed)?;
        let revision = sqlx::query_scalar(REVISION)
            .fetch_one(&mut *tx)
            .await
            .map_err(failed)?;
        let rows = sqlx::query(sql).fetch_all(&mut *tx).await.map_err(failed)?;
        tx.commit().await.map_err(failed)?;
        Ok((revision, rows))
    }
}

#[async_trait]
impl CatalogRepository for PgCatalogRepository {
    async fn revision(&self) -> Result<Uuid, DomainError> {
        sqlx::query_scalar(REVISION)
            .fetch_one(&self.pool)
            .await
            .map_err(failed)
    }

    async fn list_categories(&self) -> Result<(Uuid, Vec<Category>), DomainError> {
        let (revision, rows) = self
            .snapshot(
                "SELECT id, name, sort_order FROM categories ORDER BY sort_order ASC, name ASC",
            )
            .await?;

        Ok((
            revision,
            rows.into_iter()
                .map(|r| Category {
                    id: r.get("id"),
                    name: r.get("name"),
                    sort_order: r.get("sort_order"),
                })
                .collect(),
        ))
    }

    async fn list_visible_services(&self) -> Result<(Uuid, Vec<ServiceItem>), DomainError> {
        let (revision, rows) = self
            .snapshot(
                r#"
            SELECT id, slug, name, category_id, kind, visible
            FROM services
            WHERE visible = TRUE
              AND (slug <> 'litpage' OR NOT EXISTS (
                 SELECT 1 FROM services WHERE slug='naru-docs' AND visible AND kind='native'
              ))
            ORDER BY name ASC
            "#,
            )
            .await?;

        Ok((
            revision,
            rows.into_iter()
                .map(|r| ServiceItem {
                    id: r.get("id"),
                    slug: r.get("slug"),
                    name: r.get("name"),
                    category_id: r.get("category_id"),
                    kind: r.get("kind"),
                    visible: r.get("visible"),
                })
                .collect(),
        ))
    }
}
