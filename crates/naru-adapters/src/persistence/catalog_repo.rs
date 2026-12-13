use async_trait::async_trait;
use sqlx::{PgPool, Row};

use naru_core::application::ports::CatalogRepository;
use naru_core::domain::catalog::{Category, ServiceItem};
use naru_core::domain::error::DomainError;

pub struct PgCatalogRepository {
    pool: PgPool,
}

impl PgCatalogRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl CatalogRepository for PgCatalogRepository {
    async fn list_categories(&self) -> Result<Vec<Category>, DomainError> {
        let rows = sqlx::query(
            "SELECT id, name, sort_order FROM categories ORDER BY sort_order ASC, name ASC",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| DomainError::Internal(format!("카테고리 목록 조회 실패: {e}")))?;

        Ok(rows
            .into_iter()
            .map(|r| Category {
                id: r.get("id"),
                name: r.get("name"),
                sort_order: r.get("sort_order"),
            })
            .collect())
    }

    async fn list_visible_services(&self) -> Result<Vec<ServiceItem>, DomainError> {
        let rows = sqlx::query(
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
        .fetch_all(&self.pool)
        .await
        .map_err(|e| DomainError::Internal(format!("서비스 목록 조회 실패: {e}")))?;

        Ok(rows
            .into_iter()
            .map(|r| ServiceItem {
                id: r.get("id"),
                slug: r.get("slug"),
                name: r.get("name"),
                category_id: r.get("category_id"),
                kind: r.get("kind"),
                visible: r.get("visible"),
            })
            .collect())
    }
}
