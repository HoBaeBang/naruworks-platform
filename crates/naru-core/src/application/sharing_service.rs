use std::sync::Arc;

use bytes::Bytes;
use uuid::Uuid;

use crate::application::ports::{
    Clock, ObjectStore, OutputByteStream, SaveRevisionCommand, SharingRepository,
};
use crate::domain::auth::{generate_random_token, sha256_bytes};
use crate::domain::error::DomainError;
use crate::domain::session::MAX_UPLOAD_BYTES;
use crate::domain::sharing::{
    EditableFileContent, FileRevisionSummary, MAX_SCREEN_TEXT_PREVIEW_BYTES, MemberFileShareRecord,
    MemberGrant, PublicLinkAccessInfo, PublicLinkConfig, RasterSource, ReviewAccess,
    SaveRevisionOutcome, ScreenPreview, ScreenViewPayload, ShareRecipientInfo, ShareRole,
    SharedWithMePage, normalize_lookup_email, open_link_key, seal_link_key, text_preview,
};

pub struct SharingService {
    sharing_repo: Arc<dyn SharingRepository>,
    object_store: Arc<dyn ObjectStore>,
    clock: Arc<dyn Clock>,
    link_seal_secret: String,
    max_upload_bytes: u64,
}

impl SharingService {
    pub fn new(
        sharing_repo: Arc<dyn SharingRepository>,
        object_store: Arc<dyn ObjectStore>,
        clock: Arc<dyn Clock>,
        link_seal_secret: String,
    ) -> Self {
        Self {
            sharing_repo,
            object_store,
            clock,
            link_seal_secret,
            max_upload_bytes: MAX_UPLOAD_BYTES,
        }
    }

    pub fn issue_link_key(&self) -> crate::application::docs::forms::LinkAction {
        let key = generate_random_token();
        crate::application::docs::forms::LinkAction::Issue {
            digest: sha256_bytes(&key),
            sealed: seal_link_key(&self.link_seal_secret, &key),
        }
    }

    pub fn open_link_key(&self, sealed: &[u8]) -> Option<String> {
        open_link_key(&self.link_seal_secret, sealed)
    }

    pub async fn lookup_recipient(
        &self,
        owner_id: Uuid,
        file_id: Uuid,
        raw_email: &str,
    ) -> Result<ShareRecipientInfo, DomainError> {
        let normalized = normalize_lookup_email(raw_email)?;
        self.sharing_repo
            .lookup_share_recipient(owner_id, file_id, &normalized)
            .await
    }

    pub async fn list_file_shares(
        &self,
        owner_id: Uuid,
        file_id: Uuid,
    ) -> Result<Vec<MemberFileShareRecord>, DomainError> {
        self.sharing_repo.list_file_shares(owner_id, file_id).await
    }

    pub async fn upsert_file_share(
        &self,
        owner_id: Uuid,
        file_id: Uuid,
        grantee_member_id: Uuid,
        role: ShareRole,
        download_allowed: Option<bool>,
        review: ReviewAccess,
    ) -> Result<MemberFileShareRecord, DomainError> {
        if owner_id == grantee_member_id {
            return Err(DomainError::Unprocessable {
                code: "CANNOT_SHARE_WITH_SELF",
                message: "본인에게는 파일을 공유할 수 없습니다.".to_string(),
            });
        }
        if review != ReviewAccess::default()
            && (role != ShareRole::View || download_allowed != Some(true))
        {
            return Err(DomainError::Unprocessable {
                code: "INVALID_REVIEW_ACCESS",
                message:
                    "댓글·제안은 다운로드를 허용한 나루닥스 보기 회원에게만 설정할 수 있습니다."
                        .into(),
            });
        }
        // 편집 권한은 항상 다운로드 허용, 보기 권한은 명시값(기본 false) 적용
        let effective_download = match role {
            ShareRole::Edit => true,
            ShareRole::View => download_allowed.unwrap_or(false),
        };
        let now = self.clock.now();
        self.sharing_repo
            .set_file_share(
                owner_id,
                file_id,
                grantee_member_id,
                MemberGrant {
                    role,
                    download_allowed: effective_download,
                    review,
                },
                now,
            )
            .await
    }

    pub async fn delete_file_share(
        &self,
        owner_id: Uuid,
        file_id: Uuid,
        grantee_member_id: Uuid,
    ) -> Result<(), DomainError> {
        self.sharing_repo
            .delete_file_share(owner_id, file_id, grantee_member_id)
            .await
    }

    pub async fn list_shared_with_me(
        &self,
        member_id: Uuid,
        cursor: Option<&str>,
        limit: i64,
    ) -> Result<SharedWithMePage, DomainError> {
        if !(1..=100).contains(&limit) {
            return Err(DomainError::InvalidRequest {
                code: "INVALID_REQUEST",
                message: "limit는 1 이상 100 이하의 정수여야 합니다.".to_string(),
            });
        }
        let now = self.clock.now();
        self.sharing_repo
            .list_shared_with_me(member_id, cursor, limit, now)
            .await
    }

    pub async fn get_edit_content(
        &self,
        requester_id: Uuid,
        file_id: Uuid,
    ) -> Result<EditableFileContent, DomainError> {
        let meta = self
            .sharing_repo
            .get_editable_file_meta(requester_id, file_id)
            .await?;
        let raw = self.object_store.get_bytes(&meta.object_key).await?;
        let content_text =
            String::from_utf8(raw.to_vec()).map_err(|_| DomainError::Unprocessable {
                code: "UNSUPPORTED_EDIT_FORMAT",
                message: "텍스트 편집을 지원하지 않는 바이너리 파일입니다.".to_string(),
            })?;

        Ok(EditableFileContent {
            file_id: meta.file_id,
            name: meta.name,
            mime_type: meta.mime_type,
            current_revision_id: meta.current_revision_id,
            revision_no: meta.revision_no,
            size_bytes: meta.size_bytes,
            sha256: meta.sha256,
            content_text,
            updated_at: meta.updated_at,
        })
    }

    pub async fn list_revisions(
        &self,
        requester_id: Uuid,
        file_id: Uuid,
    ) -> Result<Vec<FileRevisionSummary>, DomainError> {
        let now = self.clock.now();
        self.sharing_repo
            .list_file_revisions(requester_id, file_id, now)
            .await
    }

    /// 동시 편집 버전 저장: `expected_revision_id` 일치 시 새 리비전 확정(최근 10개·30일 유지),
    /// 불일치 시 원본 폴더에 `이름 (충돌 사본)` 새 파일 생성(소유권=원본 소유자, 편집자 접근 허용).
    pub async fn save_revision(
        &self,
        requester_id: Uuid,
        file_id: Uuid,
        expected_revision_id: Uuid,
        content_text: &str,
    ) -> Result<SaveRevisionOutcome, DomainError> {
        let bytes = Bytes::copy_from_slice(content_text.as_bytes());
        if bytes.is_empty() {
            return Err(DomainError::Unprocessable {
                code: "EMPTY_FILE",
                message: "0바이트 파일은 저장할 수 없습니다.".to_string(),
            });
        }
        if (bytes.len() as u64) > self.max_upload_bytes {
            return Err(DomainError::PayloadTooLarge {
                code: "FILE_TOO_LARGE",
                message: "파일 크기가 최대 한도(1 GiB)를 초과했습니다.".to_string(),
            });
        }

        // 권한과 소유자 먼저 확인(무권한 요청의 스토리지 쓰기 방지)
        let meta = self
            .sharing_repo
            .get_editable_file_meta(requester_id, file_id)
            .await?;

        let object_id = Uuid::new_v4();
        self.sharing_repo
            .stage_revision_object(meta.owner_id, object_id)
            .await?;
        let object_key = format!("objects/{}/{object_id}", meta.owner_id);
        let sha256 = self
            .object_store
            .put_bytes(&object_key, bytes.clone())
            .await?;
        let now = self.clock.now();

        // 커밋 응답이 끊겨도 확정된 현재 객체를 직접 삭제하지 않는다.
        self.sharing_repo
            .save_revision_or_conflict_copy(
                SaveRevisionCommand {
                    requester_id,
                    file_id,
                    expected_revision_id,
                    object_id,
                    size_bytes: bytes.len() as i64,
                    sha256,
                },
                now,
            )
            .await
    }

    pub async fn view_member_file(
        &self,
        requester_id: Uuid,
        file_id: Uuid,
        page: Option<i32>,
    ) -> Result<ScreenViewPayload, DomainError> {
        let now = self.clock.now();
        let (info, _) = self
            .sharing_repo
            .get_member_view_descriptor(requester_id, file_id, now)
            .await?;
        self.build_view_payload(info, page).await
    }

    pub async fn thumbnail(
        &self,
        requester_id: Uuid,
        file_id: Uuid,
    ) -> Result<Option<Bytes>, DomainError> {
        const MAX_BYTES: usize = 512 * 1024;
        let descriptor = || {
            self.sharing_repo
                .get_member_view_descriptor(requester_id, file_id, self.clock.now())
        };
        let (_, Some(key)) = descriptor().await? else {
            return Ok(None);
        };
        let bytes = match self.object_store.read_prefix(&key, MAX_BYTES + 1).await {
            Ok(bytes)
                if bytes.len() <= MAX_BYTES
                    && bytes.starts_with(b"RIFF")
                    && bytes.get(8..12) == Some(b"WEBP") =>
            {
                bytes
            }
            Ok(_) | Err(DomainError::NotFound { .. }) => return Ok(None),
            Err(err) => return Err(err),
        };
        // 저장소를 읽는 사이에 발생한 공유 회수·삭제·새 버전을 확인한다.
        let (_, current) = descriptor().await?;
        Ok((current.as_ref() == Some(&key)).then_some(bytes))
    }

    pub async fn get_public_link(
        &self,
        owner_id: Uuid,
        file_id: Uuid,
    ) -> Result<Option<PublicLinkConfig>, DomainError> {
        let row_opt = self
            .sharing_repo
            .get_public_link_row(owner_id, file_id)
            .await?;
        Ok(row_opt.map(|row| PublicLinkConfig {
            file_id: row.file_id,
            enabled: row.enabled,
            download_allowed: row.download_allowed,
            link_key: row
                .link_key_sealed
                .as_deref()
                .and_then(|s| open_link_key(&self.link_seal_secret, s)),
            updated_at: row.updated_at,
        }))
    }

    pub async fn upsert_public_link(
        &self,
        owner_id: Uuid,
        file_id: Uuid,
        enabled: bool,
        download_allowed: bool,
    ) -> Result<PublicLinkConfig, DomainError> {
        let fresh_key = generate_random_token();
        let fresh_digest = sha256_bytes(&fresh_key);
        let fresh_sealed = seal_link_key(&self.link_seal_secret, &fresh_key);
        let now = self.clock.now();

        let row = self
            .sharing_repo
            .upsert_public_link(
                owner_id,
                file_id,
                enabled,
                download_allowed,
                &fresh_digest,
                &fresh_sealed,
                now,
            )
            .await?;

        Ok(PublicLinkConfig {
            file_id: row.file_id,
            enabled: row.enabled,
            download_allowed: row.download_allowed,
            link_key: row
                .link_key_sealed
                .as_deref()
                .and_then(|s| open_link_key(&self.link_seal_secret, s)),
            updated_at: row.updated_at,
        })
    }

    pub async fn delete_public_link(
        &self,
        owner_id: Uuid,
        file_id: Uuid,
    ) -> Result<(), DomainError> {
        self.sharing_repo
            .delete_public_link(owner_id, file_id)
            .await
    }

    pub async fn get_public_link_metadata(
        &self,
        raw_link_key: &str,
    ) -> Result<PublicLinkAccessInfo, DomainError> {
        let digest = sha256_bytes(raw_link_key);
        let now = self.clock.now();
        self.sharing_repo.resolve_public_link(&digest, now).await
    }

    pub async fn view_public_link(
        &self,
        raw_link_key: &str,
        page: Option<i32>,
    ) -> Result<ScreenViewPayload, DomainError> {
        let info = self.get_public_link_metadata(raw_link_key).await?;
        self.build_view_payload(info, page).await
    }

    pub async fn download_public_link(
        &self,
        raw_link_key: &str,
    ) -> Result<(PublicLinkAccessInfo, OutputByteStream), DomainError> {
        let info = self.get_public_link_metadata(raw_link_key).await?;
        if !info.download_allowed {
            return Err(DomainError::Forbidden {
                code: "DOWNLOAD_FORBIDDEN",
                message: "이 링크는 화면 보기 전용이며 원본 파일을 내려받을 수 없습니다."
                    .to_string(),
            });
        }
        let stream = self.object_store.get_stream(&info.object_key).await?;
        Ok((info, stream))
    }

    async fn build_view_payload(
        &self,
        info: PublicLinkAccessInfo,
        page: Option<i32>,
    ) -> Result<ScreenViewPayload, DomainError> {
        let mime = info
            .mime_type
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        let page = page.unwrap_or(1);
        if page < 1 || (page != 1 && mime != "application/pdf") {
            return Err(DomainError::InvalidRequest {
                code: "INVALID_PREVIEW_PAGE",
                message: "PDF 쪽 번호는 1부터 지정할 수 있습니다.".into(),
            });
        }
        let preview = if mime.starts_with("text/")
            || matches!(mime.as_str(), "application/json" | "application/xml")
        {
            let prefix = self
                .object_store
                .read_prefix(&info.object_key, MAX_SCREEN_TEXT_PREVIEW_BYTES)
                .await?;
            text_preview(&prefix, info.size_bytes)
        } else if mime.starts_with("image/") {
            self.object_store
                .render_preview(&info.object_key, RasterSource::Image)
                .await?
        } else if mime == "application/pdf" {
            self.object_store
                .render_preview(&info.object_key, RasterSource::Pdf { page })
                .await?
        } else {
            ScreenPreview::MetadataOnly
        };

        Ok(ScreenViewPayload {
            file_id: info.file_id,
            name: info.name,
            mime_type: info.mime_type,
            size_bytes: info.size_bytes,
            download_allowed: info.download_allowed,
            preview,
        })
    }
}
