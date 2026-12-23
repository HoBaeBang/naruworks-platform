use std::sync::Arc;

use chrono::Duration;
use uuid::Uuid;

use crate::application::ports::{
    AuthRepository, Clock, CompleteLoginOutcome, GoogleOidcClient, OAuthLoginAttempt, OAuthTxStore,
    RotateSessionResult,
};
use crate::domain::auth::{
    ActiveSessionContext, compute_csrf_token, compute_pkce_s256, generate_random_token,
    sanitize_return_to, sha256_bytes, verify_csrf_token,
};
use crate::domain::error::DomainError;
use crate::domain::session::is_session_expired;

pub struct StartGoogleLoginOutput {
    pub redirect_url: String,
    pub browser_binding: String,
}

pub struct RefreshSessionOutput {
    pub raw_session_token: String,
    pub csrf_token: String,
    pub max_age_seconds: i64,
}

pub struct AuthService {
    auth_repo: Arc<dyn AuthRepository>,
    google_oidc: Arc<dyn GoogleOidcClient>,
    tx_store: Arc<dyn OAuthTxStore>,
    clock: Arc<dyn Clock>,
    csrf_secret: String,
    admin_emails: Vec<String>,
    private_owner: Option<String>,
}

impl AuthService {
    pub fn new(
        auth_repo: Arc<dyn AuthRepository>,
        google_oidc: Arc<dyn GoogleOidcClient>,
        tx_store: Arc<dyn OAuthTxStore>,
        clock: Arc<dyn Clock>,
        csrf_secret: String,
        admin_emails: Vec<String>,
    ) -> Self {
        Self {
            auth_repo,
            google_oidc,
            tx_store,
            clock,
            csrf_secret,
            admin_emails,
            private_owner: None,
        }
    }

    /// 개인 배포에서는 Google이 직접 관리하는 Gmail 주소 한 개만 받는다.
    pub fn with_private_owner(mut self, email: &str) -> Result<Self, &'static str> {
        let email = email.to_ascii_lowercase();
        let invalid = "개인용 소유자 Gmail 주소를 확인하세요";
        let name = email.strip_suffix("@gmail.com").ok_or(invalid)?;
        if name.is_empty()
            || name.len() > 64
            || name.split('.').any(str::is_empty)
            || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.')
        {
            return Err(invalid);
        }
        self.private_owner = Some(email);
        Ok(self)
    }

    pub fn is_private(&self) -> bool {
        self.private_owner.is_some()
    }

    fn check_owner(&self, email: &str) -> Result<(), DomainError> {
        if let Some(owner) = &self.private_owner
            && !owner.eq_ignore_ascii_case(email)
        {
            return Err(DomainError::Unauthorized {
                code: "AUTH_REQUIRED",
                message: "로그인이 필요합니다.".to_string(),
            });
        }
        Ok(())
    }

    pub fn is_admin_email(&self, email: &str) -> bool {
        let lower = email.trim().to_ascii_lowercase();
        self.admin_emails.iter().any(|a| a == &lower)
    }

    pub fn csrf_token_for(&self, raw_session_token: &str) -> String {
        compute_csrf_token(&self.csrf_secret, raw_session_token)
    }

    pub fn verify_csrf(&self, raw_session_token: &str, provided: &str) -> bool {
        verify_csrf_token(&self.csrf_secret, raw_session_token, provided)
    }

    pub async fn start_google_login(
        &self,
        return_to: Option<&str>,
    ) -> Result<StartGoogleLoginOutput, DomainError> {
        let state = generate_random_token();
        let nonce = generate_random_token();
        let pkce_verifier = generate_random_token();
        let browser_binding = generate_random_token();
        let pkce_challenge = compute_pkce_s256(&pkce_verifier);
        let safe_return_to = sanitize_return_to(return_to);
        let now = self.clock.now();

        let attempt = OAuthLoginAttempt {
            state: state.clone(),
            nonce: nonce.clone(),
            pkce_verifier,
            browser_binding: browser_binding.clone(),
            return_to: safe_return_to,
            expires_at: now + Duration::minutes(10),
        };
        self.tx_store.save(attempt).await?;

        let redirect_url = self
            .google_oidc
            .build_authorize_url(&state, &nonce, &pkce_challenge)?;

        Ok(StartGoogleLoginOutput {
            redirect_url,
            browser_binding,
        })
    }

    pub async fn consume_oauth_attempt(
        &self,
        state: &str,
        browser_binding: Option<&str>,
    ) -> Result<OAuthLoginAttempt, DomainError> {
        let Some(attempt) = self.tx_store.take(state).await? else {
            return Err(DomainError::InvalidRequest {
                code: "INVALID_LOGIN_CALLBACK",
                message: "유효하지 않거나 만료된 로그인 요청입니다.".to_string(),
            });
        };

        let now = self.clock.now();
        if now >= attempt.expires_at {
            return Err(DomainError::InvalidRequest {
                code: "INVALID_LOGIN_CALLBACK",
                message: "로그인 요청 시간이 만료되었습니다.".to_string(),
            });
        }

        let Some(provided_binding) = browser_binding else {
            return Err(DomainError::InvalidRequest {
                code: "INVALID_LOGIN_CALLBACK",
                message: "브라우저 로그인 검증 정보가 누락되었습니다.".to_string(),
            });
        };

        if attempt.browser_binding != provided_binding {
            return Err(DomainError::InvalidRequest {
                code: "INVALID_LOGIN_CALLBACK",
                message: "브라우저 로그인 검증 정보가 일치하지 않습니다.".to_string(),
            });
        }

        Ok(attempt)
    }

    pub async fn complete_google_login(
        &self,
        attempt: &OAuthLoginAttempt,
        code: &str,
    ) -> Result<CompleteLoginOutcome, DomainError> {
        let identity = self
            .google_oidc
            .exchange_code_and_verify(code, &attempt.pkce_verifier, &attempt.nonce)
            .await?;

        if !identity.email_verified {
            return Err(DomainError::Unauthorized {
                code: "EMAIL_NOT_VERIFIED",
                message: "이메일 인증이 완료된 Google 계정만 이용할 수 있습니다.".to_string(),
            });
        }

        self.check_owner(&identity.email)?;
        let raw_session_token = generate_random_token();
        let digest = sha256_bytes(&raw_session_token);
        let now = self.clock.now();

        self.auth_repo
            .upsert_member_and_create_session(&identity, &raw_session_token, &digest, now)
            .await
    }

    pub async fn authenticate_session(
        &self,
        raw_session_token: &str,
        record_activity: bool,
    ) -> Result<ActiveSessionContext, DomainError> {
        let digest = sha256_bytes(raw_session_token);
        let Some(mut ctx) = self.auth_repo.find_session_by_digest(&digest).await? else {
            return Err(DomainError::Unauthorized {
                code: "AUTH_REQUIRED",
                message: "로그인이 필요합니다.".to_string(),
            });
        };

        self.check_owner(&ctx.member.google_email)?;
        let now = self.clock.now();
        if ctx.member.withdrawn_at.is_some() {
            return Err(DomainError::Unauthorized {
                code: "AUTH_REQUIRED",
                message: "탈퇴한 계정입니다.".to_string(),
            });
        }

        if is_session_expired(
            ctx.session.login_started_at,
            ctx.session.last_activity_at,
            now,
        ) {
            let _ = self
                .auth_repo
                .revoke_session_and_enqueue_backchannel(ctx.session.id, now)
                .await;
            return Err(DomainError::Unauthorized {
                code: "SESSION_EXPIRED",
                message: "세션이 만료되었습니다. 다시 로그인해 주세요.".to_string(),
            });
        }

        ctx.is_admin = self.is_admin_email(&ctx.member.google_email);

        if record_activity {
            let _ = self
                .auth_repo
                .touch_session_activity(ctx.session.id, now)
                .await;
        }

        Ok(ctx)
    }

    pub async fn refresh_session(
        &self,
        session_id: Uuid,
        current_raw_token: &str,
    ) -> Result<RefreshSessionOutput, DomainError> {
        let current_digest = sha256_bytes(current_raw_token);
        let new_raw_token = generate_random_token();
        let new_digest = sha256_bytes(&new_raw_token);
        let now = self.clock.now();

        match self
            .auth_repo
            .rotate_session_credential(session_id, &current_digest, &new_digest, now)
            .await?
        {
            RotateSessionResult::Rotated(session) => {
                let absolute_deadline = session.login_started_at + Duration::days(30);
                let max_age_seconds = (absolute_deadline - now).num_seconds().max(0);
                let csrf_token = self.csrf_token_for(&new_raw_token);
                Ok(RefreshSessionOutput {
                    raw_session_token: new_raw_token,
                    csrf_token,
                    max_age_seconds,
                })
            }
            RotateSessionResult::Expired => Err(DomainError::Unauthorized {
                code: "SESSION_EXPIRED",
                message: "세션이 만료되었습니다. 다시 로그인해 주세요.".to_string(),
            }),
            RotateSessionResult::Suspended => Err(DomainError::Forbidden {
                code: "MEMBER_SUSPENDED",
                message: "정지된 계정입니다. 관리자에게 문의해 주세요.".to_string(),
            }),
        }
    }

    pub async fn logout_current_device(&self, session_id: Uuid) -> Result<(), DomainError> {
        let now = self.clock.now();
        self.auth_repo
            .revoke_session_and_enqueue_backchannel(session_id, now)
            .await
    }
}
