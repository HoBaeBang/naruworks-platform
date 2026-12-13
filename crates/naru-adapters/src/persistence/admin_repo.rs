use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use naru_core::application::ports::AdminRepository;
use naru_core::domain::admin::{
    AdminAuditLogRecord, AdminCategorySummary, AdminMemberPage, AdminMemberSummary,
    AdminOpenSourceSummary, AdminServiceAssignment, VisibilityScope,
};
use naru_core::domain::error::DomainError;

pub struct PgAdminRepository {
    pool: PgPool,
}

impl PgAdminRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl AdminRepository for PgAdminRepository {
    async fn list_members(
        &self,
        page: i64,
        page_size: i64,
    ) -> Result<AdminMemberPage, DomainError> {
        let total_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*)::BIGINT FROM members WHERE withdrawn_at IS NULL")
                .fetch_one(&self.pool)
                .await
                .map_err(|e| DomainError::Internal(format!("회원 총수 조회 실패: {e}")))?;

        let total_pages = if total_count == 0 {
            0
        } else {
            (total_count + page_size - 1) / page_size
        };
        let offset = (page - 1) * page_size;

        let rows = sqlx::query(
            r#"
            SELECT
                m.id AS member_id,
                COALESCE(ms.display_name, m.google_name) AS effective_name,
                m.google_email AS email,
                m.suspended
            FROM members m
            LEFT JOIN member_settings ms ON ms.member_id = m.id
            WHERE m.withdrawn_at IS NULL
            ORDER BY m.created_at DESC, m.id ASC
            LIMIT $1 OFFSET $2
            "#,
        )
        .bind(page_size)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| DomainError::Internal(format!("관리자 회원 목록 조회 실패: {e}")))?;

        let items = rows
            .into_iter()
            .map(|r| AdminMemberSummary {
                member_id: r.get("member_id"),
                effective_name: r.get("effective_name"),
                email: r.get("email"),
                suspended: r.get("suspended"),
            })
            .collect();

        Ok(AdminMemberPage {
            page,
            page_size,
            total_count,
            total_pages,
            items,
        })
    }

    async fn set_member_suspension(
        &self,
        actor_id: Uuid,
        target_member_id: Uuid,
        suspended: bool,
        request_id: &str,
        now: DateTime<Utc>,
    ) -> Result<AdminMemberSummary, DomainError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 시작 실패: {e}")))?;

        let row = sqlx::query(
            r#"
            UPDATE members
            SET suspended = $2, updated_at = $3
            WHERE id = $1 AND withdrawn_at IS NULL
            RETURNING id, google_name, google_email, suspended
            "#,
        )
        .bind(target_member_id)
        .bind(suspended)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| DomainError::Internal(format!("회원 정지 상태 변경 실패: {e}")))?;

        let Some(row) = row else {
            return Err(DomainError::NotFound {
                code: "MEMBER_NOT_FOUND",
                message: "대상 회원을 찾을 수 없습니다.".to_string(),
            });
        };

        let action = if suspended {
            "member_suspend"
        } else {
            "member_unsuspend"
        };
        sqlx::query(
            r#"
            INSERT INTO admin_audit_logs (actor_id, action, target_type, target_id, request_id, occurred_at)
            VALUES ($1, $2, 'member', $3, $4, $5)
            "#,
        )
        .bind(actor_id)
        .bind(action)
        .bind(target_member_id)
        .bind(request_id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(|e| DomainError::Internal(format!("회원 정지 감사 기록 저장 실패: {e}")))?;

        let display_name: Option<String> =
            sqlx::query_scalar("SELECT display_name FROM member_settings WHERE member_id = $1")
                .bind(target_member_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(|e| DomainError::Internal(format!("표시 이름 조회 실패: {e}")))?
                .flatten();

        tx.commit()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 커밋 실패: {e}")))?;

        let google_name: String = row.get("google_name");
        Ok(AdminMemberSummary {
            member_id: row.get("id"),
            effective_name: display_name.unwrap_or(google_name),
            email: row.get("google_email"),
            suspended: row.get("suspended"),
        })
    }

    async fn list_visibility_services(
        &self,
        scope: VisibilityScope,
    ) -> Result<Vec<AdminOpenSourceSummary>, DomainError> {
        let rows = sqlx::query(
            r#"
            SELECT id, slug, name, category_id, visible
            FROM services
            WHERE kind = 'oss' OR ($1 AND kind='native' AND slug='naru-docs')
            ORDER BY name ASC, id ASC
            "#,
        )
        .bind(scope == VisibilityScope::ManagedServices)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| DomainError::Internal(format!("서비스 목록 조회 실패: {e}")))?;

        Ok(rows
            .into_iter()
            .map(|r| AdminOpenSourceSummary {
                id: r.get("id"),
                slug: r.get("slug"),
                name: r.get("name"),
                category_id: r.get("category_id"),
                visible: r.get("visible"),
            })
            .collect())
    }

    async fn set_service_visibility(
        &self,
        scope: VisibilityScope,
        actor_id: Uuid,
        service_id: Uuid,
        visible: bool,
        request_id: &str,
        now: DateTime<Utc>,
    ) -> Result<AdminOpenSourceSummary, DomainError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 시작 실패: {e}")))?;

        let row = sqlx::query(
            r#"
            UPDATE services
            SET visible = $2, updated_at = $3
            WHERE id = $1 AND (kind = 'oss' OR ($4 AND kind='native' AND slug='naru-docs'))
            RETURNING id, slug, name, category_id, visible, kind
            "#,
        )
        .bind(service_id)
        .bind(visible)
        .bind(now)
        .bind(scope == VisibilityScope::ManagedServices)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| DomainError::Internal(format!("서비스 노출 상태 변경 실패: {e}")))?;

        let Some(row) = row else {
            return Err(DomainError::NotFound {
                code: if scope == VisibilityScope::OpenSourceOnly {
                    "OPEN_SOURCE_NOT_FOUND"
                } else {
                    "SERVICE_NOT_FOUND"
                },
                message: "대상 서비스를 찾을 수 없습니다.".to_string(),
            });
        };

        let action = match (row.get::<String, _>("kind").as_str(), visible) {
            ("oss", true) => "oss_show",
            ("oss", false) => "oss_hide",
            (_, true) => "service_show",
            (_, false) => "service_hide",
        };
        sqlx::query(
            r#"
            INSERT INTO admin_audit_logs (actor_id, action, target_type, target_id, request_id, occurred_at)
            VALUES ($1, $2, 'service', $3, $4, $5)
            "#,
        )
        .bind(actor_id)
        .bind(action)
        .bind(service_id)
        .bind(request_id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(|e| DomainError::Internal(format!("서비스 감사 기록 저장 실패: {e}")))?;

        tx.commit()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 커밋 실패: {e}")))?;

        Ok(AdminOpenSourceSummary {
            id: row.get("id"),
            slug: row.get("slug"),
            name: row.get("name"),
            category_id: row.get("category_id"),
            visible: row.get("visible"),
        })
    }

    async fn list_categories(&self) -> Result<Vec<AdminCategorySummary>, DomainError> {
        let rows = sqlx::query(
            r#"
            SELECT
                c.id,
                c.name,
                c.sort_order,
                COUNT(s.id)::BIGINT AS assigned_service_count
            FROM categories c
            LEFT JOIN services s ON s.category_id = c.id
            GROUP BY c.id
            ORDER BY c.sort_order ASC, c.name ASC
            "#,
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| DomainError::Internal(format!("관리자 카테고리 목록 조회 실패: {e}")))?;

        Ok(rows
            .into_iter()
            .map(|r| AdminCategorySummary {
                id: r.get("id"),
                name: r.get("name"),
                sort_order: r.get("sort_order"),
                assigned_service_count: r.get("assigned_service_count"),
            })
            .collect())
    }

    async fn create_category(
        &self,
        name: &str,
        sort_order: Option<i32>,
        now: DateTime<Utc>,
    ) -> Result<AdminCategorySummary, DomainError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 시작 실패: {e}")))?;

        let order = match sort_order {
            Some(o) => o,
            None => sqlx::query_scalar("SELECT COALESCE(MAX(sort_order), 0) + 1 FROM categories")
                .fetch_one(&mut *tx)
                .await
                .map_err(|e| DomainError::Internal(format!("카테고리 순서 계산 실패: {e}")))?,
        };

        let id = Uuid::new_v4();
        let res = sqlx::query(
            r#"
            INSERT INTO categories (id, name, sort_order, created_at, updated_at)
            VALUES ($1, $2, $3, $4, $4)
            "#,
        )
        .bind(id)
        .bind(name)
        .bind(order)
        .bind(now)
        .execute(&mut *tx)
        .await;

        if let Err(err) = res {
            if let sqlx::Error::Database(db_err) = &err
                && db_err.code().as_deref() == Some("23505")
            {
                return Err(DomainError::Conflict {
                    code: "CATEGORY_NAME_CONFLICT",
                    message: "이미 존재하는 카테고리 이름입니다.".to_string(),
                });
            }
            return Err(DomainError::Internal(format!("카테고리 생성 실패: {err}")));
        }

        tx.commit()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 커밋 실패: {e}")))?;

        Ok(AdminCategorySummary {
            id,
            name: name.to_string(),
            sort_order: order,
            assigned_service_count: 0,
        })
    }

    async fn update_category(
        &self,
        category_id: Uuid,
        name: Option<&str>,
        sort_order: Option<i32>,
        now: DateTime<Utc>,
    ) -> Result<AdminCategorySummary, DomainError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 시작 실패: {e}")))?;

        let row =
            sqlx::query("SELECT id, name, sort_order FROM categories WHERE id = $1 FOR UPDATE")
                .bind(category_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(|e| DomainError::Internal(format!("카테고리 조회 실패: {e}")))?;

        let Some(row) = row else {
            return Err(DomainError::NotFound {
                code: "CATEGORY_NOT_FOUND",
                message: "카테고리를 찾을 수 없습니다.".to_string(),
            });
        };

        let cur_name: String = row.get("name");
        let cur_order: i32 = row.get("sort_order");
        let next_name = name.map(ToString::to_string).unwrap_or(cur_name);
        let next_order = sort_order.unwrap_or(cur_order);

        let res = sqlx::query(
            "UPDATE categories SET name = $2, sort_order = $3, updated_at = $4 WHERE id = $1",
        )
        .bind(category_id)
        .bind(&next_name)
        .bind(next_order)
        .bind(now)
        .execute(&mut *tx)
        .await;

        if let Err(err) = res {
            if let sqlx::Error::Database(db_err) = &err
                && db_err.code().as_deref() == Some("23505")
            {
                return Err(DomainError::Conflict {
                    code: "CATEGORY_NAME_CONFLICT",
                    message: "이미 존재하는 카테고리 이름입니다.".to_string(),
                });
            }
            return Err(DomainError::Internal(format!("카테고리 수정 실패: {err}")));
        }

        let assigned_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*)::BIGINT FROM services WHERE category_id = $1")
                .bind(category_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(|e| DomainError::Internal(format!("배정 서비스 수 조회 실패: {e}")))?;

        tx.commit()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 커밋 실패: {e}")))?;

        Ok(AdminCategorySummary {
            id: category_id,
            name: next_name,
            sort_order: next_order,
            assigned_service_count: assigned_count,
        })
    }

    async fn delete_category(&self, category_id: Uuid) -> Result<(), DomainError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 시작 실패: {e}")))?;

        let exists: Option<Uuid> =
            sqlx::query_scalar("SELECT id FROM categories WHERE id = $1 FOR UPDATE")
                .bind(category_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(|e| DomainError::Internal(format!("카테고리 조회 실패: {e}")))?;

        if exists.is_none() {
            return Err(DomainError::NotFound {
                code: "CATEGORY_NOT_FOUND",
                message: "삭제할 카테고리를 찾을 수 없습니다.".to_string(),
            });
        }

        let assigned_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*)::BIGINT FROM services WHERE category_id = $1")
                .bind(category_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(|e| DomainError::Internal(format!("배정 서비스 확인 실패: {e}")))?;

        if assigned_count > 0 {
            return Err(DomainError::Conflict {
                code: "CATEGORY_HAS_ASSIGNED_SERVICES",
                message: "배정된 서비스가 있는 카테고리는 삭제할 수 없습니다. 먼저 서비스를 다른 카테고리로 옮겨 주세요."
                    .to_string(),
            });
        }

        sqlx::query("DELETE FROM categories WHERE id = $1")
            .bind(category_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| DomainError::Internal(format!("카테고리 삭제 실패: {e}")))?;

        tx.commit()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 커밋 실패: {e}")))?;
        Ok(())
    }

    async fn list_service_assignments(&self) -> Result<Vec<AdminServiceAssignment>, DomainError> {
        let rows = sqlx::query(
            r#"
            SELECT
                s.id,
                s.slug,
                s.name,
                s.kind,
                s.visible,
                s.category_id,
                c.name AS category_name
            FROM services s
            JOIN categories c ON c.id = s.category_id
            ORDER BY c.sort_order ASC, s.name ASC
            "#,
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| DomainError::Internal(format!("서비스 배정 목록 조회 실패: {e}")))?;

        Ok(rows
            .into_iter()
            .map(|r| AdminServiceAssignment {
                id: r.get("id"),
                slug: r.get("slug"),
                name: r.get("name"),
                kind: r.get("kind"),
                visible: r.get("visible"),
                category_id: r.get("category_id"),
                category_name: r.get("category_name"),
            })
            .collect())
    }

    async fn assign_service_category(
        &self,
        service_id: Uuid,
        category_id: Uuid,
        now: DateTime<Utc>,
    ) -> Result<AdminServiceAssignment, DomainError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 시작 실패: {e}")))?;

        let category_name: Option<String> =
            sqlx::query_scalar("SELECT name FROM categories WHERE id = $1")
                .bind(category_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(|e| DomainError::Internal(format!("대상 카테고리 조회 실패: {e}")))?;

        let Some(category_name) = category_name else {
            return Err(DomainError::NotFound {
                code: "CATEGORY_NOT_FOUND",
                message: "배정할 카테고리를 찾을 수 없습니다.".to_string(),
            });
        };

        let row = sqlx::query(
            r#"
            UPDATE services
            SET category_id = $2, updated_at = $3
            WHERE id = $1
            RETURNING id, slug, name, kind, visible, category_id
            "#,
        )
        .bind(service_id)
        .bind(category_id)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| DomainError::Internal(format!("서비스 카테고리 배정 실패: {e}")))?;

        let Some(row) = row else {
            return Err(DomainError::NotFound {
                code: "SERVICE_NOT_FOUND",
                message: "배정할 서비스를 찾을 수 없습니다.".to_string(),
            });
        };

        tx.commit()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 커밋 실패: {e}")))?;

        Ok(AdminServiceAssignment {
            id: row.get("id"),
            slug: row.get("slug"),
            name: row.get("name"),
            kind: row.get("kind"),
            visible: row.get("visible"),
            category_id: row.get("category_id"),
            category_name,
        })
    }

    async fn list_audit_logs(&self, limit: i64) -> Result<Vec<AdminAuditLogRecord>, DomainError> {
        let rows = sqlx::query(
            r#"
            SELECT id, actor_id, action, target_type, target_id, request_id, occurred_at
            FROM admin_audit_logs
            ORDER BY occurred_at DESC, id DESC
            LIMIT $1
            "#,
        )
        .bind(limit)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| DomainError::Internal(format!("관리자 감사 기록 조회 실패: {e}")))?;

        Ok(rows
            .into_iter()
            .map(|r| AdminAuditLogRecord {
                id: r.get("id"),
                actor_id: r.get("actor_id"),
                action: r.get("action"),
                target_type: r.get("target_type"),
                target_id: r.get("target_id"),
                request_id: r.get("request_id"),
                occurred_at: r.get("occurred_at"),
            })
            .collect())
    }
}
