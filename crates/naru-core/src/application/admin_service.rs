use std::sync::Arc;

use uuid::Uuid;

use crate::application::ports::{AdminRepository, Clock};
use crate::domain::admin::{
    ADMIN_MEMBERS_PAGE_SIZE, AdminAuditLogRecord, AdminCategorySummary, AdminMemberPage,
    AdminMemberSummary, AdminOpenSourceSummary, AdminServiceAssignment, VisibilityScope,
    validate_category_name,
};
use crate::domain::error::DomainError;

pub struct AdminService {
    admin_repo: Arc<dyn AdminRepository>,
    clock: Arc<dyn Clock>,
}

impl AdminService {
    pub fn new(admin_repo: Arc<dyn AdminRepository>, clock: Arc<dyn Clock>) -> Self {
        Self { admin_repo, clock }
    }

    /// 회원 목록 조회: 20명 고정 페이지네이션(검색·정렬 제외, 01-SPEC.md §2.5).
    pub async fn list_members(&self, page: i64) -> Result<AdminMemberPage, DomainError> {
        if page < 1 {
            return Err(DomainError::InvalidRequest {
                code: "INVALID_REQUEST",
                message: "page는 1 이상의 정수여야 합니다.".to_string(),
            });
        }
        self.admin_repo
            .list_members(page, ADMIN_MEMBERS_PAGE_SIZE)
            .await
    }

    pub async fn set_member_suspension(
        &self,
        actor_id: Uuid,
        target_member_id: Uuid,
        suspended: bool,
        request_id: &str,
    ) -> Result<AdminMemberSummary, DomainError> {
        if actor_id == target_member_id && suspended {
            return Err(DomainError::Unprocessable {
                code: "CANNOT_SUSPEND_SELF",
                message: "관리자 본인 계정은 정지할 수 없습니다.".to_string(),
            });
        }
        let now = self.clock.now();
        self.admin_repo
            .set_member_suspension(actor_id, target_member_id, suspended, request_id, now)
            .await
    }

    pub async fn list_visibility_services(
        &self,
        scope: VisibilityScope,
    ) -> Result<Vec<AdminOpenSourceSummary>, DomainError> {
        self.admin_repo.list_visibility_services(scope).await
    }

    pub async fn set_service_visibility(
        &self,
        scope: VisibilityScope,
        actor_id: Uuid,
        service_id: Uuid,
        visible: bool,
        request_id: &str,
    ) -> Result<AdminOpenSourceSummary, DomainError> {
        let now = self.clock.now();
        self.admin_repo
            .set_service_visibility(scope, actor_id, service_id, visible, request_id, now)
            .await
    }

    pub async fn list_categories(&self) -> Result<Vec<AdminCategorySummary>, DomainError> {
        self.admin_repo.list_categories().await
    }

    pub async fn create_category(
        &self,
        raw_name: &str,
        sort_order: Option<i32>,
    ) -> Result<AdminCategorySummary, DomainError> {
        let name = validate_category_name(raw_name)?;
        let now = self.clock.now();
        self.admin_repo
            .create_category(&name, sort_order, now)
            .await
    }

    pub async fn update_category(
        &self,
        category_id: Uuid,
        raw_name: Option<&str>,
        sort_order: Option<i32>,
    ) -> Result<AdminCategorySummary, DomainError> {
        let validated_name = match raw_name {
            Some(r) => Some(validate_category_name(r)?),
            None => None,
        };
        if validated_name.is_none() && sort_order.is_none() {
            return Err(DomainError::InvalidRequest {
                code: "INVALID_REQUEST",
                message: "변경할 카테고리 이름 또는 정렬 순서를 지정해야 합니다.".to_string(),
            });
        }
        let now = self.clock.now();
        self.admin_repo
            .update_category(category_id, validated_name.as_deref(), sort_order, now)
            .await
    }

    pub async fn delete_category(&self, category_id: Uuid) -> Result<(), DomainError> {
        self.admin_repo.delete_category(category_id).await
    }

    pub async fn list_service_assignments(
        &self,
    ) -> Result<Vec<AdminServiceAssignment>, DomainError> {
        self.admin_repo.list_service_assignments().await
    }

    pub async fn assign_service_category(
        &self,
        service_id: Uuid,
        category_id: Uuid,
    ) -> Result<AdminServiceAssignment, DomainError> {
        let now = self.clock.now();
        self.admin_repo
            .assign_service_category(service_id, category_id, now)
            .await
    }

    pub async fn list_audit_logs(
        &self,
        limit: i64,
    ) -> Result<Vec<AdminAuditLogRecord>, DomainError> {
        if !(1..=200).contains(&limit) {
            return Err(DomainError::InvalidRequest {
                code: "INVALID_REQUEST",
                message: "limit는 1 이상 200 이하의 정수여야 합니다.".to_string(),
            });
        }
        self.admin_repo.list_audit_logs(limit).await
    }
}
