use async_trait::async_trait;
use bytes::Bytes;
use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::domain::auth::{
    ActiveSessionContext, GoogleOidcIdentity, Language, Member, MemberSettings, SessionRecord,
    Theme,
};
use crate::domain::catalog::{Category, ServiceItem};
use crate::domain::error::DomainError;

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
    async fn delete_if_exists(&self, key: &str) -> Result<(), DomainError>;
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
    async fn list_categories(&self) -> Result<Vec<Category>, DomainError>;
    async fn list_visible_services(&self) -> Result<Vec<ServiceItem>, DomainError>;
}
