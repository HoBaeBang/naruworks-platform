use std::collections::HashSet;

use chrono::{DateTime, Utc};
use hmac::{Hmac, Mac};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use subtle::ConstantTimeEq;
use uuid::Uuid;

use crate::domain::drive::DriveItemSummary;
use crate::domain::error::DomainError;

type HmacSha256 = Hmac<Sha256>;

/// 버전 보관 최대 개수 (DEC-123 / FR-DRV-006).
pub const MAX_FILE_REVISIONS: usize = 10;
/// 버전 보관 일수 (30일).
pub const FILE_REVISION_RETENTION_DAYS: i64 = 30;
/// 화면용 텍스트 미리보기 최대 크기 (256 KiB).
pub const MAX_SCREEN_TEXT_PREVIEW_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShareRole {
    View,
    Edit,
}

impl ShareRole {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::View => "view",
            Self::Edit => "edit",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, DomainError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "view" => Ok(Self::View),
            "edit" => Ok(Self::Edit),
            _ => Err(DomainError::Unprocessable {
                code: "INVALID_SHARE_ROLE",
                message: "공유 권한은 view 또는 edit만 지정할 수 있습니다.".to_string(),
            }),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ShareRecipientInfo {
    pub member_id: Uuid,
    pub effective_name: String,
    pub email: String,
    pub photo_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct MemberFileShareRecord {
    pub file_id: Uuid,
    pub grantee_member_id: Uuid,
    pub effective_name: String,
    pub email: String,
    pub photo_url: Option<String>,
    pub role: ShareRole,
    pub download_allowed: bool,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct SharedWithMeItem {
    pub file_id: Uuid,
    pub name: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub is_litpage_doc: bool,
    pub thumbnail_status: String,
    pub owner_name: String,
    pub owner_email: String,
    pub role: ShareRole,
    pub effective_role: ShareRole,
    pub download_allowed: bool,
    pub can_edit: bool,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct SharedWithMePage {
    pub items: Vec<SharedWithMeItem>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone)]
pub struct EditableFileMeta {
    pub file_id: Uuid,
    pub owner_id: Uuid,
    pub parent_id: Option<Uuid>,
    pub name: String,
    pub mime_type: String,
    pub current_revision_id: Uuid,
    pub revision_no: i32,
    pub object_key: String,
    pub size_bytes: i64,
    pub sha256: String,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct EditableFileContent {
    pub file_id: Uuid,
    pub name: String,
    pub mime_type: String,
    pub current_revision_id: Uuid,
    pub revision_no: i32,
    pub size_bytes: i64,
    pub sha256: String,
    pub content_text: String,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct FileRevisionSummary {
    pub id: Uuid,
    pub revision_no: i32,
    pub size_bytes: i64,
    pub sha256: String,
    pub created_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub enum SaveRevisionOutcome {
    Updated {
        file: DriveItemSummary,
        revision_id: Uuid,
        revision_no: i32,
        pruned_object_keys: Vec<String>,
    },
    ConflictCopyCreated {
        conflict_copy: DriveItemSummary,
        revision_id: Uuid,
        revision_no: i32,
    },
}

#[derive(Debug, Clone)]
pub struct PublicLinkConfig {
    pub file_id: Uuid,
    pub enabled: bool,
    pub download_allowed: bool,
    pub link_key: Option<String>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct PublicLinkAccessInfo {
    pub file_id: Uuid,
    pub name: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub object_key: String,
    pub download_allowed: bool,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct ScreenViewPayload {
    pub file_id: Uuid,
    pub name: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub render_mode: &'static str,
    pub download_allowed: bool,
    pub preview_text: Option<String>,
    pub truncated: bool,
    pub notice: Option<String>,
}

/// 동시 편집 충돌 사본 이름 생성 (DEC-124, 01-SPEC.md §4 #5 기본안).
/// 첫 충돌: `회의록 (충돌 사본).md`, 이후 중복 시 `회의록 (충돌 사본 2).md`, `회의록 (충돌 사본 3).md`...
pub fn resolve_conflict_copy_name(existing: &HashSet<String>, original_name: &str) -> String {
    let (stem, ext) = match original_name.rfind('.') {
        Some(idx) if idx > 0 && idx < original_name.len() - 1 => {
            (&original_name[..idx], &original_name[idx..])
        }
        _ => (original_name, ""),
    };

    let first = format!("{stem} (충돌 사본){ext}");
    if !existing.contains(&first) {
        return first;
    }

    let mut n: usize = 2;
    loop {
        let candidate = format!("{stem} (충돌 사본 {n}){ext}");
        if !existing.contains(&candidate) {
            return candidate;
        }
        n += 1;
    }
}

/// 화면용 콘텐츠 표현 생성(원본 보호용 — 원본 바이너리 첨부 대신 화면 표시용 안전한 표현 반환).
pub fn build_screen_view_payload(
    file_id: Uuid,
    name: String,
    mime_type: String,
    size_bytes: i64,
    download_allowed: bool,
    raw_bytes: Option<&[u8]>,
) -> ScreenViewPayload {
    let lower_mime = mime_type.to_ascii_lowercase();
    let is_text_like = lower_mime.starts_with("text/")
        || lower_mime == "application/json"
        || lower_mime == "application/xml";
    if is_text_like && let Some(bytes) = raw_bytes {
        let truncated = bytes.len() > MAX_SCREEN_TEXT_PREVIEW_BYTES;
        let slice = if truncated {
            &bytes[..MAX_SCREEN_TEXT_PREVIEW_BYTES]
        } else {
            bytes
        };
        let text = String::from_utf8_lossy(slice).into_owned();
        return ScreenViewPayload {
            file_id,
            name,
            mime_type,
            size_bytes,
            render_mode: "text_preview",
            download_allowed,
            preview_text: Some(text),
            truncated,
            notice: if download_allowed {
                None
            } else {
                Some("화면 보기 전용 파일입니다. 원본 다운로드는 제한되어 있습니다.".to_string())
            },
        };
    }

    let render_mode = if lower_mime.starts_with("image/") {
        "image_preview"
    } else if lower_mime == "application/pdf" {
        "pdf_preview"
    } else {
        "metadata_only"
    };

    ScreenViewPayload {
        file_id,
        name,
        mime_type,
        size_bytes,
        render_mode,
        download_allowed,
        preview_text: None,
        truncated: false,
        notice: if download_allowed {
            None
        } else {
            Some("화면 보기 전용 파일입니다. 원본 다운로드는 제한되어 있습니다.".to_string())
        },
    }
}

/// 이메일 완전 일치 검색 입력 최소 형식 검증.
pub fn normalize_lookup_email(raw: &str) -> Result<String, DomainError> {
    let trimmed = raw.trim().to_ascii_lowercase();
    let Some((local, domain)) = trimmed.split_once('@') else {
        return Err(DomainError::Unprocessable {
            code: "INVALID_EMAIL",
            message: "전체 이메일 주소를 입력해 주세요.".to_string(),
        });
    };
    if local.is_empty()
        || domain.is_empty()
        || !domain.contains('.')
        || trimmed.contains(char::is_whitespace)
    {
        return Err(DomainError::Unprocessable {
            code: "INVALID_EMAIL",
            message: "올바른 전체 이메일 주소를 입력해 주세요.".to_string(),
        });
    }
    Ok(trimmed)
}

/// 공개 링크 키를 DB에 원문 저장하지 않고 소유자 복사 요청 시에만 복호화할 수 있도록
/// Encrypt-then-MAC(HMAC-SHA256 CTR + 32B MAC)으로 봉인한다.
pub fn seal_link_key(master_secret: &str, plaintext_key: &str) -> Vec<u8> {
    let mut nonce = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut nonce);

    let enc_key = derive_subkey(master_secret, b"naru-link-enc-v1");
    let mac_key = derive_subkey(master_secret, b"naru-link-mac-v1");

    let pt = plaintext_key.as_bytes();
    let ciphertext = xor_keystream(&enc_key, &nonce, pt);

    let mut mac = HmacSha256::new_from_slice(&mac_key).expect("HMAC accepts any key");
    mac.update(&nonce);
    mac.update(&ciphertext);
    let tag = mac.finalize().into_bytes();

    let mut out = Vec::with_capacity(16 + ciphertext.len() + 32);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ciphertext);
    out.extend_from_slice(&tag);
    out
}

pub fn open_link_key(master_secret: &str, sealed: &[u8]) -> Option<String> {
    if sealed.len() < 16 + 32 + 1 {
        return None;
    }
    let nonce = &sealed[..16];
    let ciphertext = &sealed[16..sealed.len() - 32];
    let provided_tag = &sealed[sealed.len() - 32..];

    let enc_key = derive_subkey(master_secret, b"naru-link-enc-v1");
    let mac_key = derive_subkey(master_secret, b"naru-link-mac-v1");

    let mut mac = HmacSha256::new_from_slice(&mac_key).expect("HMAC accepts any key");
    mac.update(nonce);
    mac.update(ciphertext);
    let expected_tag = mac.finalize().into_bytes();

    if !bool::from(expected_tag.as_slice().ct_eq(provided_tag)) {
        return None;
    }

    let plaintext = xor_keystream(&enc_key, nonce, ciphertext);
    String::from_utf8(plaintext).ok()
}

fn derive_subkey(master_secret: &str, purpose: &[u8]) -> [u8; 32] {
    let mut mac = HmacSha256::new_from_slice(master_secret.as_bytes()).expect("HMAC accepts key");
    mac.update(purpose);
    let bytes = mac.finalize().into_bytes();
    let mut out = [0u8; 32];
    out.copy_from_slice(&bytes);
    out
}

fn xor_keystream(enc_key: &[u8; 32], nonce: &[u8], input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    let mut counter: u32 = 0;
    for chunk in input.chunks(32) {
        let mut mac = HmacSha256::new_from_slice(enc_key).expect("HMAC accepts key");
        mac.update(nonce);
        mac.update(&counter.to_be_bytes());
        let pad = mac.finalize().into_bytes();
        for (i, &b) in chunk.iter().enumerate() {
            out.push(b ^ pad[i]);
        }
        counter = counter.wrapping_add(1);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conflict_copy_names_increment_cleanly() {
        let mut existing = HashSet::new();
        assert_eq!(
            resolve_conflict_copy_name(&existing, "회의록.md"),
            "회의록 (충돌 사본).md"
        );
        existing.insert("회의록 (충돌 사본).md".to_string());
        assert_eq!(
            resolve_conflict_copy_name(&existing, "회의록.md"),
            "회의록 (충돌 사본 2).md"
        );
        existing.insert("회의록 (충돌 사본 2).md".to_string());
        assert_eq!(
            resolve_conflict_copy_name(&existing, "회의록.md"),
            "회의록 (충돌 사본 3).md"
        );
        assert_eq!(
            resolve_conflict_copy_name(&HashSet::new(), "README"),
            "README (충돌 사본)"
        );
    }

    #[test]
    fn seal_and_open_link_key_roundtrip_and_reject_tamper() {
        let secret = "test-master-secret-key";
        let key = "abcdefghijklmnopqrstuvwxyz0123456789ABCDEFG";
        let mut sealed = seal_link_key(secret, key);
        assert_eq!(open_link_key(secret, &sealed).as_deref(), Some(key));
        assert_eq!(open_link_key("wrong-secret", &sealed), None);

        // 1비트 변조 시 거부
        sealed[20] ^= 0x01;
        assert_eq!(open_link_key(secret, &sealed), None);
    }

    #[test]
    fn normalize_lookup_email_requires_full_email() {
        assert_eq!(
            normalize_lookup_email("  Alice@Example.COM ").unwrap(),
            "alice@example.com"
        );
        assert!(normalize_lookup_email("alice").is_err());
        assert!(normalize_lookup_email("alice@localhost").is_err());
        assert!(normalize_lookup_email("@example.com").is_err());
    }
}
