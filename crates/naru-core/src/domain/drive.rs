use std::collections::HashSet;

use chrono::{DateTime, Utc};
use chrono_tz::Asia::Seoul;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::domain::error::DomainError;
use crate::domain::retention::retention_expires_at;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DriveItemKind {
    Folder,
    File,
}

impl DriveItemKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Folder => "folder",
            Self::File => "file",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, DomainError> {
        match raw {
            "folder" => Ok(Self::Folder),
            "file" => Ok(Self::File),
            _ => Err(DomainError::Internal(format!(
                "알 수 없는 드라이브 항목 종류: {raw}"
            ))),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Breadcrumb {
    pub id: Uuid,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct DriveItemSummary {
    pub document_id: Option<Uuid>,
    pub id: Uuid,
    pub parent_id: Option<Uuid>,
    pub kind: DriveItemKind,
    pub name: String,
    pub mime_type: Option<String>,
    pub size_bytes: Option<i64>,
    pub is_litpage_doc: bool,
    pub thumbnail_status: Option<String>,
    pub shared: bool,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct DriveItemPage {
    pub breadcrumbs: Vec<Breadcrumb>,
    pub items: Vec<DriveItemSummary>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone)]
pub struct TrashItemSummary {
    pub id: Uuid,
    pub kind: DriveItemKind,
    pub name: String,
    pub mime_type: Option<String>,
    pub size_bytes: Option<i64>,
    pub is_litpage_doc: bool,
    pub trashed_at: DateTime<Utc>,
    pub remaining_calendar_days: i64,
    pub original_path: String,
}

#[derive(Debug, Clone)]
pub struct TrashPage {
    pub items: Vec<TrashItemSummary>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SkippedUploadFile {
    pub relative_path: String,
    pub reason: &'static str,
}

#[derive(Debug, Clone)]
pub struct FolderUploadResult {
    pub root_folder: DriveItemSummary,
    pub uploaded_count: usize,
    pub skipped: Vec<SkippedUploadFile>,
}

#[derive(Debug, Clone)]
pub struct StoredObjectMeta {
    pub object_key: String,
    pub size_bytes: u64,
    pub sha256: String,
}

#[derive(Debug, Clone)]
pub struct FileDownloadDescriptor {
    pub file_id: Uuid,
    pub name: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub object_key: String,
}

#[derive(Debug, Clone)]
pub struct UploadSessionRecord {
    pub id: Uuid,
    pub owner_id: Uuid,
    pub parent_id: Option<Uuid>,
    pub desired_name: String,
    pub mime_type: String,
    pub expected_size_bytes: Option<i64>,
    pub status: String,
    pub created_at: DateTime<Utc>,
}

/// 폴더·파일 단건 이름 검증 (빈 이름, 경로 구분자, 제어문자, `.`/`..` 거부).
pub fn validate_entry_name(raw: &str) -> Result<String, DomainError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 255 {
        return Err(DomainError::Unprocessable {
            code: "INVALID_ENTRY_NAME",
            message: "이름은 1자 이상 255바이트 이하여야 합니다.".to_string(),
        });
    }
    if trimmed == "."
        || trimmed == ".."
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.chars().any(|c| c.is_control())
    {
        return Err(DomainError::Unprocessable {
            code: "INVALID_ENTRY_NAME",
            message: "이름에 사용할 수 없는 문자가 포함되어 있습니다.".to_string(),
        });
    }
    Ok(trimmed.to_string())
}

/// 폴더 통째 업로드 시 상대 경로를 세그먼트 배열로 안전하게 정규화한다.
pub fn parse_relative_upload_path(raw: &str) -> Result<Vec<String>, DomainError> {
    let normalized = raw.replace('\\', "/");
    let trimmed = normalized.trim().trim_start_matches("./");
    if trimmed.is_empty() || trimmed.starts_with('/') {
        return Err(DomainError::Unprocessable {
            code: "INVALID_RELATIVE_PATH",
            message: "유효하지 않은 상대 경로입니다.".to_string(),
        });
    }

    let mut segments = Vec::new();
    for part in trimmed.split('/') {
        if part.is_empty() {
            continue;
        }
        segments.push(validate_entry_name(part)?);
    }

    if segments.is_empty() {
        return Err(DomainError::Unprocessable {
            code: "INVALID_RELATIVE_PATH",
            message: "유효한 파일 경로가 없습니다.".to_string(),
        });
    }
    Ok(segments)
}

/// 동일 위치 이름 충돌 시 `(1)`, `(2)`, `(3)` 순으로 첫 빈 번호를 부여한다 (DEC-108).
/// 파일은 마지막 확장자 앞에 번호를 붙이고(`report (1).pdf`), 폴더나 확장자 없는 파일은 끝에 붙인다(`프로젝트 (1)`).
pub fn resolve_conflict_name(existing: &HashSet<String>, desired: &str, is_folder: bool) -> String {
    if !existing.contains(desired) {
        return desired.to_string();
    }

    let (stem, ext) = if is_folder {
        (desired, "")
    } else {
        match desired.rfind('.') {
            Some(idx) if idx > 0 && idx < desired.len() - 1 => (&desired[..idx], &desired[idx..]),
            _ => (desired, ""),
        }
    };

    let mut n: usize = 1;
    loop {
        let candidate = format!("{stem} ({n}){ext}");
        if !existing.contains(&candidate) {
            return candidate;
        }
        n += 1;
    }
}

/// Asia/Seoul 자정 경계 기준 자동 삭제까지 남은 달력 일수를 계산한다 (DEC-126).
pub fn remaining_calendar_days(trashed_at: DateTime<Utc>, now: DateTime<Utc>) -> i64 {
    let expires_at = retention_expires_at(trashed_at);
    if now >= expires_at {
        return 0;
    }
    let now_kst_date = now.with_timezone(&Seoul).date_naive();
    let exp_kst_date = expires_at.with_timezone(&Seoul).date_naive();
    (exp_kst_date - now_kst_date).num_days().max(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn entry_name_validation_rejects_traversal_and_blank() {
        assert_eq!(validate_entry_name("  문서.pdf ").unwrap(), "문서.pdf");
        assert!(validate_entry_name("").is_err());
        assert!(validate_entry_name("   ").is_err());
        assert!(validate_entry_name(".").is_err());
        assert!(validate_entry_name("..").is_err());
        assert!(validate_entry_name("a/b").is_err());
        assert!(validate_entry_name("a\\b").is_err());
    }

    #[test]
    fn conflict_name_assigns_lowest_available_number() {
        let mut existing = HashSet::new();
        existing.insert("report.pdf".to_string());
        assert_eq!(
            resolve_conflict_name(&existing, "report.pdf", false),
            "report (1).pdf"
        );

        existing.insert("report (1).pdf".to_string());
        existing.insert("report (3).pdf".to_string());
        assert_eq!(
            resolve_conflict_name(&existing, "report.pdf", false),
            "report (2).pdf"
        );

        let mut folders = HashSet::new();
        folders.insert("프로젝트".to_string());
        folders.insert("프로젝트 (1)".to_string());
        assert_eq!(
            resolve_conflict_name(&folders, "프로젝트", true),
            "프로젝트 (2)"
        );
    }

    #[test]
    fn relative_path_normalizes_and_rejects_traversal() {
        assert_eq!(
            parse_relative_upload_path("proj/sub/a.txt").unwrap(),
            vec!["proj", "sub", "a.txt"]
        );
        assert!(parse_relative_upload_path("../secret.txt").is_err());
        assert!(parse_relative_upload_path("/etc/passwd").is_err());
    }

    #[test]
    fn remaining_days_counts_kst_calendar_days() {
        // 2026-12-08 01:00 KST (= 2026-12-07 16:00 UTC) 삭제 -> 당일(1일째) 남은 일수 30일
        let trashed = Utc.with_ymd_and_hms(2026, 12, 7, 16, 0, 0).unwrap();
        assert_eq!(remaining_calendar_days(trashed, trashed), 30);

        // 다음날 KST 00:00 (= 2026-12-08 15:00 UTC) -> 29일 남음
        let next_day = Utc.with_ymd_and_hms(2026, 12, 8, 15, 0, 0).unwrap();
        assert_eq!(remaining_calendar_days(trashed, next_day), 29);
    }
}
