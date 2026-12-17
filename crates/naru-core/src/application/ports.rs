use std::pin::Pin;

use async_trait::async_trait;
use bytes::Bytes;
use chrono::{DateTime, Utc};
use futures_util::Stream;
use uuid::Uuid;

use crate::domain::admin::{
    AdminAuditLogRecord, AdminCategorySummary, AdminMemberPage, AdminMemberSummary,
    AdminOpenSourceSummary, AdminServiceAssignment, VisibilityScope,
};
use crate::domain::auth::{
    ActiveSessionContext, GoogleOidcIdentity, Language, Member, MemberSettings, SessionRecord,
    Theme,
};
use crate::domain::catalog::{Category, ServiceItem};
use crate::domain::drive::{
    DriveItemPage, DriveItemSummary, FileDownloadDescriptor, StoredObjectMeta, TrashPage,
    UploadSessionRecord,
};
use crate::domain::error::DomainError;
use crate::domain::sharing::{
    EditableFileMeta, FileRevisionSummary, MemberFileShareRecord, MemberGrant,
    PublicLinkAccessInfo, RasterSource, SaveRevisionOutcome, ScreenPreview, ShareRecipientInfo,
    ShareRole, SharedWithMePage,
};

pub type InputByteStream<'a> = Pin<Box<dyn Stream<Item = Result<Bytes, DomainError>> + Send + 'a>>;
pub type OutputByteStream =
    Pin<Box<dyn Stream<Item = Result<Bytes, DomainError>> + Send + 'static>>;

/// 시스템 시각 주입 포트 (단위 테스트에서 시간 경계 결정적 검증용).
pub trait Clock: Send + Sync {
    fn now(&self) -> DateTime<Utc>;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}

/// 저장소 추상화 포트 (1차: 로컬 FS, 추후 S3/MinIO 교체 가능).
#[async_trait]
pub trait ObjectStore: Send + Sync {
    async fn put_bytes(&self, key: &str, data: Bytes) -> Result<String, DomainError>;
    async fn get_bytes(&self, key: &str) -> Result<Bytes, DomainError>;
    async fn read_prefix(&self, key: &str, limit: usize) -> Result<Bytes, DomainError>;
    async fn render_preview(
        &self,
        key: &str,
        source: RasterSource,
    ) -> Result<ScreenPreview, DomainError>;
    async fn delete_if_exists(&self, key: &str) -> Result<(), DomainError>;

    /// 단일 스트림을 임시 경로에 기록하며 `1..=max_bytes` 경계를 강제하고 원자적으로 확정한다.
    async fn put_stream<'a>(
        &self,
        key: &str,
        stream: InputByteStream<'a>,
        max_bytes: u64,
    ) -> Result<StoredObjectMeta, DomainError>;

    /// 확정 객체를 청크 스트림으로 열어 다운로드에 제공한다.
    async fn get_stream(&self, key: &str) -> Result<OutputByteStream, DomainError>;

    /// 분할 업로드 파트 1개를 저장한다.
    async fn put_part<'a>(
        &self,
        upload_id: Uuid,
        part_number: i32,
        stream: InputByteStream<'a>,
        max_part_bytes: u64,
    ) -> Result<StoredObjectMeta, DomainError>;

    /// 파트별 크기와 해시를 검증해 순서대로 조립한다. 세션 확정·취소 후 파트를 정리한다.
    async fn assemble_parts(
        &self,
        upload_id: Uuid,
        parts: &[UploadPartRecord],
        dest_key: &str,
        max_total_bytes: u64,
    ) -> Result<StoredObjectMeta, DomainError>;

    /// 분할 업로드 임시 파트 디렉토리를 정리한다.
    async fn cleanup_upload_parts(&self, upload_id: Uuid) -> Result<(), DomainError>;
}

/// Google OIDC RP 어댑터 포트.
#[async_trait]
pub trait GoogleOidcClient: Send + Sync {
    fn build_authorize_url(
        &self,
        state: &str,
        nonce: &str,
        pkce_challenge: &str,
    ) -> Result<String, DomainError>;

    async fn exchange_code_and_verify(
        &self,
        code: &str,
        pkce_verifier: &str,
        expected_nonce: &str,
    ) -> Result<GoogleOidcIdentity, DomainError>;
}

/// OAuth 로그인 시도 일회용 상태 저장 포트.
#[derive(Debug, Clone)]
pub struct OAuthLoginAttempt {
    pub state: String,
    pub nonce: String,
    pub pkce_verifier: String,
    pub browser_binding: String,
    pub return_to: String,
    pub expires_at: DateTime<Utc>,
}

#[async_trait]
pub trait OAuthTxStore: Send + Sync {
    async fn save(&self, attempt: OAuthLoginAttempt) -> Result<(), DomainError>;
    async fn take(&self, state: &str) -> Result<Option<OAuthLoginAttempt>, DomainError>;
}

/// 로그인 콜백 처리 결과.
#[derive(Debug, Clone)]
pub enum CompleteLoginOutcome {
    Authenticated {
        session: SessionRecord,
        raw_session_token: String,
        member: Box<Member>,
        data_restored: bool,
    },
    Suspended {
        data_restored: bool,
    },
}

/// 인증·세션 영속 포트.
#[async_trait]
pub trait AuthRepository: Send + Sync {
    async fn upsert_member_and_create_session(
        &self,
        identity: &GoogleOidcIdentity,
        raw_session_token: &str,
        credential_digest: &[u8; 32],
        now: DateTime<Utc>,
    ) -> Result<CompleteLoginOutcome, DomainError>;

    async fn find_session_by_digest(
        &self,
        credential_digest: &[u8; 32],
    ) -> Result<Option<ActiveSessionContext>, DomainError>;

    async fn touch_session_activity(
        &self,
        session_id: Uuid,
        now: DateTime<Utc>,
    ) -> Result<(), DomainError>;

    async fn rotate_session_credential(
        &self,
        session_id: Uuid,
        current_digest: &[u8; 32],
        new_digest: &[u8; 32],
        now: DateTime<Utc>,
    ) -> Result<RotateSessionResult, DomainError>;

    async fn revoke_session_and_enqueue_backchannel(
        &self,
        session_id: Uuid,
        now: DateTime<Utc>,
    ) -> Result<(), DomainError>;
}

#[derive(Debug, Clone)]
pub enum RotateSessionResult {
    Rotated(SessionRecord),
    Expired,
    Suspended,
}

#[derive(Debug, Clone)]
pub struct ProfileData {
    pub member: Member,
    pub settings: MemberSettings,
    pub drive_used_bytes: i64,
    pub is_admin: bool,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateProfileCommand {
    pub display_name: Option<String>,
    pub language: Option<Language>,
    pub theme: Option<Theme>,
}

/// 계정·프로필·탈퇴 영속 포트.
#[async_trait]
pub trait AccountRepository: Send + Sync {
    async fn get_profile(
        &self,
        member_id: Uuid,
        is_admin: bool,
    ) -> Result<ProfileData, DomainError>;

    async fn update_profile(
        &self,
        member_id: Uuid,
        cmd: UpdateProfileCommand,
        is_admin: bool,
        now: DateTime<Utc>,
    ) -> Result<ProfileData, DomainError>;

    /// 탈퇴 처리: withdrawn_at 기록 + 전체 세션 폐기 + 타인에게서 받은 공유 즉시 회수.
    async fn withdraw_member(&self, member_id: Uuid, now: DateTime<Utc>)
    -> Result<(), DomainError>;
}

/// 카탈로그 영속 포트.
#[async_trait]
pub trait CatalogRepository: Send + Sync {
    async fn revision(&self) -> Result<Uuid, DomainError>;
    async fn list_categories(&self) -> Result<(Uuid, Vec<Category>), DomainError>;
    async fn list_visible_services(&self) -> Result<(Uuid, Vec<ServiceItem>), DomainError>;
}

#[derive(Debug, Clone)]
pub struct UpdateFolderCommand {
    pub name: Option<String>,
    pub parent_id: Option<Option<Uuid>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadPartRecord {
    pub number: i32,
    pub size_bytes: i64,
    pub sha256: String,
}

#[derive(Debug, Clone)]
pub struct UploadCompletion {
    pub id: Uuid,
    pub parts: Vec<UploadPartRecord>,
}

#[derive(Debug, Clone)]
pub struct NewFileRecord {
    /// 분할 업로드일 때 파일과 같은 트랜잭션에서 완료할 세션.
    pub upload: Option<UploadCompletion>,
    pub owner_id: Uuid,
    pub parent_id: Option<Uuid>,
    pub desired_name: String,
    pub mime_type: String,
    pub object_key: String,
    pub size_bytes: i64,
    pub sha256: String,
    pub is_litpage_doc: bool,
}

/// 나루 드라이브·휴지통·분할 업로드 세션 영속 포트.
#[async_trait]
pub trait DriveRepository: Send + Sync {
    async fn verify_active_folder(
        &self,
        owner_id: Uuid,
        folder_id: Uuid,
    ) -> Result<(), DomainError>;

    async fn list_items(
        &self,
        owner_id: Uuid,
        parent_id: Option<Uuid>,
        cursor: Option<&str>,
        limit: i64,
    ) -> Result<DriveItemPage, DomainError>;

    async fn create_folder(
        &self,
        owner_id: Uuid,
        parent_id: Option<Uuid>,
        name: &str,
        auto_rename_on_conflict: bool,
        now: DateTime<Utc>,
    ) -> Result<DriveItemSummary, DomainError>;

    /// 폴더 업로드용: 동일 이름이 이미 존재하면 그 폴더를 반환하고, 없으면 생성한다.
    async fn ensure_child_folder(
        &self,
        owner_id: Uuid,
        parent_id: Uuid,
        name: &str,
        now: DateTime<Utc>,
    ) -> Result<DriveItemSummary, DomainError>;

    async fn update_folder(
        &self,
        owner_id: Uuid,
        folder_id: Uuid,
        cmd: UpdateFolderCommand,
        now: DateTime<Utc>,
    ) -> Result<DriveItemSummary, DomainError>;

    /// 파일 메타데이터 + 첫 리비전 + 썸네일 비동기 잡을 원자적으로 확정한다(이름 충돌 시 자동 넘버링).
    async fn create_file_with_auto_rename(
        &self,
        record: NewFileRecord,
        now: DateTime<Utc>,
    ) -> Result<DriveItemSummary, DomainError>;

    /// 다운로드 권한(소유자 또는 다운로드 허용 공유, 휴지통·탈퇴 보관 제외)을 검증하고 파일 정보를 반환한다.
    async fn get_download_descriptor(
        &self,
        requester_id: Uuid,
        file_id: Uuid,
    ) -> Result<FileDownloadDescriptor, DomainError>;

    async fn trash_item(
        &self,
        owner_id: Uuid,
        item_id: Uuid,
        now: DateTime<Utc>,
    ) -> Result<(), DomainError>;

    async fn list_trash(
        &self,
        owner_id: Uuid,
        cursor: Option<&str>,
        limit: i64,
        now: DateTime<Utc>,
    ) -> Result<TrashPage, DomainError>;

    async fn restore_item(
        &self,
        owner_id: Uuid,
        item_id: Uuid,
        now: DateTime<Utc>,
    ) -> Result<DriveItemSummary, DomainError>;

    async fn create_upload_session(
        &self,
        owner_id: Uuid,
        parent_id: Option<Uuid>,
        desired_name: &str,
        mime_type: &str,
        expected_size_bytes: Option<i64>,
        now: DateTime<Utc>,
    ) -> Result<UploadSessionRecord, DomainError>;

    async fn get_upload_session(
        &self,
        owner_id: Uuid,
        upload_id: Uuid,
    ) -> Result<UploadSessionRecord, DomainError>;

    async fn upsert_upload_part(
        &self,
        upload_id: Uuid,
        part_number: i32,
        size_bytes: i64,
        sha256: &str,
        now: DateTime<Utc>,
    ) -> Result<(), DomainError>;

    async fn list_upload_parts(
        &self,
        upload_id: Uuid,
    ) -> Result<Vec<UploadPartRecord>, DomainError>;

    async fn abort_upload_session(
        &self,
        owner_id: Uuid,
        upload_id: Uuid,
        now: DateTime<Utc>,
    ) -> Result<(), DomainError>;
}

#[derive(Debug, Clone)]
pub struct SaveRevisionCommand {
    pub requester_id: Uuid,
    pub file_id: Uuid,
    pub expected_revision_id: Uuid,
    pub object_id: Uuid,
    pub size_bytes: i64,
    pub sha256: String,
}

#[derive(Debug, Clone)]
pub struct RawPublicLinkRow {
    pub file_id: Uuid,
    pub enabled: bool,
    pub download_allowed: bool,
    pub link_key_sealed: Option<Vec<u8>>,
    pub updated_at: DateTime<Utc>,
}

/// 회원 공유 · 공유받은 파일 · 동시 편집 충돌 사본 · 비회원 공개 링크 영속 포트.
#[async_trait]
pub trait SharingRepository: Send + Sync {
    async fn lookup_share_recipient(
        &self,
        owner_id: Uuid,
        file_id: Uuid,
        normalized_email: &str,
    ) -> Result<ShareRecipientInfo, DomainError>;

    async fn list_file_shares(
        &self,
        owner_id: Uuid,
        file_id: Uuid,
    ) -> Result<Vec<MemberFileShareRecord>, DomainError>;

    async fn upsert_file_share(
        &self,
        owner_id: Uuid,
        file_id: Uuid,
        grantee_member_id: Uuid,
        role: ShareRole,
        download_allowed: bool,
        now: DateTime<Utc>,
    ) -> Result<MemberFileShareRecord, DomainError> {
        self.set_file_share(
            owner_id,
            file_id,
            grantee_member_id,
            MemberGrant {
                role,
                download_allowed,
                review: Default::default(),
            },
            now,
        )
        .await
    }

    async fn set_file_share(
        &self,
        owner_id: Uuid,
        file_id: Uuid,
        grantee_member_id: Uuid,
        grant: MemberGrant,
        now: DateTime<Utc>,
    ) -> Result<MemberFileShareRecord, DomainError>;

    async fn delete_file_share(
        &self,
        owner_id: Uuid,
        file_id: Uuid,
        grantee_member_id: Uuid,
    ) -> Result<(), DomainError>;

    async fn list_shared_with_me(
        &self,
        member_id: Uuid,
        cursor: Option<&str>,
        limit: i64,
        now: DateTime<Utc>,
    ) -> Result<SharedWithMePage, DomainError>;

    async fn get_editable_file_meta(
        &self,
        requester_id: Uuid,
        file_id: Uuid,
    ) -> Result<EditableFileMeta, DomainError>;

    async fn list_file_revisions(
        &self,
        requester_id: Uuid,
        file_id: Uuid,
        now: DateTime<Utc>,
    ) -> Result<Vec<FileRevisionSummary>, DomainError>;

    /// 저장이 중단된 경우에도 미확정 객체를 회수할 수 있게 기록한다.
    async fn stage_revision_object(
        &self,
        owner_id: Uuid,
        object_id: Uuid,
    ) -> Result<(), DomainError>;

    async fn save_revision_or_conflict_copy(
        &self,
        cmd: SaveRevisionCommand,
        now: DateTime<Utc>,
    ) -> Result<SaveRevisionOutcome, DomainError>;

    async fn get_member_view_descriptor(
        &self,
        requester_id: Uuid,
        file_id: Uuid,
        now: DateTime<Utc>,
    ) -> Result<(PublicLinkAccessInfo, Option<String>), DomainError>;

    async fn get_public_link_row(
        &self,
        owner_id: Uuid,
        file_id: Uuid,
    ) -> Result<Option<RawPublicLinkRow>, DomainError>;

    #[allow(clippy::too_many_arguments)]
    async fn upsert_public_link(
        &self,
        owner_id: Uuid,
        file_id: Uuid,
        enabled: bool,
        download_allowed: bool,
        new_digest: &[u8; 32],
        new_sealed: &[u8],
        now: DateTime<Utc>,
    ) -> Result<RawPublicLinkRow, DomainError>;

    async fn delete_public_link(&self, owner_id: Uuid, file_id: Uuid) -> Result<(), DomainError>;

    async fn resolve_public_link(
        &self,
        link_key_digest: &[u8; 32],
        now: DateTime<Utc>,
    ) -> Result<PublicLinkAccessInfo, DomainError>;
}

/// 관리자(회원 20명 고정 페이지·정지/해제·오픈소스 노출·카테고리/서비스 배정·감사 로그) 영속 포트.
#[async_trait]
pub trait AdminRepository: Send + Sync {
    async fn list_members(&self, page: i64, page_size: i64)
    -> Result<AdminMemberPage, DomainError>;

    async fn set_member_suspension(
        &self,
        actor_id: Uuid,
        target_member_id: Uuid,
        suspended: bool,
        request_id: &str,
        now: DateTime<Utc>,
    ) -> Result<AdminMemberSummary, DomainError>;

    async fn list_visibility_services(
        &self,
        scope: VisibilityScope,
    ) -> Result<Vec<AdminOpenSourceSummary>, DomainError>;

    async fn set_service_visibility(
        &self,
        scope: VisibilityScope,
        actor_id: Uuid,
        service_id: Uuid,
        visible: bool,
        request_id: &str,
        now: DateTime<Utc>,
    ) -> Result<AdminOpenSourceSummary, DomainError>;

    async fn list_categories(&self) -> Result<Vec<AdminCategorySummary>, DomainError>;

    async fn create_category(
        &self,
        name: &str,
        sort_order: Option<i32>,
        now: DateTime<Utc>,
    ) -> Result<AdminCategorySummary, DomainError>;

    async fn update_category(
        &self,
        category_id: Uuid,
        name: Option<&str>,
        sort_order: Option<i32>,
        now: DateTime<Utc>,
    ) -> Result<AdminCategorySummary, DomainError>;

    async fn delete_category(&self, category_id: Uuid) -> Result<(), DomainError>;

    async fn list_service_assignments(&self) -> Result<Vec<AdminServiceAssignment>, DomainError>;

    async fn assign_service_category(
        &self,
        service_id: Uuid,
        category_id: Uuid,
        now: DateTime<Utc>,
    ) -> Result<AdminServiceAssignment, DomainError>;

    async fn list_audit_logs(&self, limit: i64) -> Result<Vec<AdminAuditLogRecord>, DomainError>;
}
