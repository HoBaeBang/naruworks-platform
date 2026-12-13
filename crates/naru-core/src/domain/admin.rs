use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::domain::error::DomainError;

/// 관리자 회원 목록 고정 페이지 크기 (01-SPEC.md §2.5: 20명 고정, 검색·정렬 없음).
pub const ADMIN_MEMBERS_PAGE_SIZE: i64 = 20;

/// 카테고리 이름 최대 길이 (DB CHECK length(trim(name)) BETWEEN 1 AND 50).
pub const MAX_CATEGORY_NAME_CHARS: usize = 50;

#[derive(Debug, Clone)]
pub struct AdminMemberSummary {
    pub member_id: Uuid,
    pub effective_name: String,
    pub email: String,
    pub suspended: bool,
}

#[derive(Debug, Clone)]
pub struct AdminMemberPage {
    pub page: i64,
    pub page_size: i64,
    pub total_count: i64,
    pub total_pages: i64,
    pub items: Vec<AdminMemberSummary>,
}

#[derive(Debug, Clone)]
pub struct AdminOpenSourceSummary {
    pub id: Uuid,
    pub slug: String,
    pub name: String,
    pub category_id: Uuid,
    pub visible: bool,
}

#[derive(Debug, Clone)]
pub struct AdminCategorySummary {
    pub id: Uuid,
    pub name: String,
    pub sort_order: i32,
    pub assigned_service_count: i64,
}

#[derive(Debug, Clone)]
pub struct AdminServiceAssignment {
    pub id: Uuid,
    pub slug: String,
    pub name: String,
    pub kind: String,
    pub visible: bool,
    pub category_id: Uuid,
    pub category_name: String,
}

#[derive(Debug, Clone)]
pub struct AdminAuditLogRecord {
    pub id: i64,
    pub actor_id: Uuid,
    pub action: String,
    pub target_type: String,
    pub target_id: Uuid,
    pub request_id: String,
    pub occurred_at: DateTime<Utc>,
}

pub fn validate_category_name(raw: &str) -> Result<String, DomainError> {
    let trimmed = raw.trim();
    let char_len = trimmed.chars().count();
    if char_len == 0 || char_len > MAX_CATEGORY_NAME_CHARS {
        return Err(DomainError::Unprocessable {
            code: "INVALID_CATEGORY_NAME",
            message: "카테고리 이름은 공백 제외 1자 이상 50자 이하여야 합니다.".to_string(),
        });
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Err(DomainError::Unprocessable {
            code: "INVALID_CATEGORY_NAME",
            message: "카테고리 이름에 제어 문자를 사용할 수 없습니다.".to_string(),
        });
    }
    Ok(trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn category_name_validation_checks_bounds_and_controls() {
        assert_eq!(
            validate_category_name("  협업 도구  ").unwrap(),
            "협업 도구"
        );
        assert!(validate_category_name("").is_err());
        assert!(validate_category_name("   ").is_err());
        assert!(validate_category_name(&"가".repeat(51)).is_err());
        assert!(validate_category_name("문서\n줄바꿈").is_err());
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum VisibilityScope {
    OpenSourceOnly,
    ManagedServices,
}
