use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use naru_core::application::ports::{AuthRepository, CompleteLoginOutcome, RotateSessionResult};
use naru_core::domain::auth::{
    ActiveSessionContext, GoogleOidcIdentity, Language, Member, MemberSettings, SessionRecord,
    Theme,
};
use naru_core::domain::error::DomainError;
use naru_core::domain::retention::is_retention_expired;
use naru_core::domain::session::is_session_expired;

pub struct PgAuthRepository {
    pool: PgPool,
}

impl PgAuthRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl AuthRepository for PgAuthRepository {
    async fn upsert_member_and_create_session(
        &self,
        identity: &GoogleOidcIdentity,
        raw_session_token: &str,
        credential_digest: &[u8; 32],
        now: DateTime<Utc>,
    ) -> Result<CompleteLoginOutcome, DomainError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 시작 실패: {e}")))?;

        let existing = sqlx::query(
            r#"
            SELECT id, google_subject, google_name, google_email, photo_url, suspended, withdrawn_at
            FROM members
            WHERE google_subject = $1
            FOR UPDATE
            "#,
        )
        .bind(&identity.subject)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| DomainError::Internal(format!("회원 조회 실패: {e}")))?;

        let (member, data_restored) = match existing {
            None => {
                let member_id = Uuid::new_v4();
                sqlx::query(
                    r#"
                    INSERT INTO members (id, google_subject, google_name, google_email, photo_url, suspended, withdrawn_at, created_at, updated_at)
                    VALUES ($1, $2, $3, $4, $5, FALSE, NULL, $6, $6)
                    "#,
                )
                .bind(member_id)
                .bind(&identity.subject)
                .bind(&identity.name)
                .bind(&identity.email)
                .bind(&identity.photo_url)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(|e| DomainError::Internal(format!("신규 회원 생성 실패: {e}")))?;

                sqlx::query(
                    r#"
                    INSERT INTO member_settings (member_id, display_name, language, theme, updated_at)
                    VALUES ($1, NULL, NULL, 'system', $2)
                    "#,
                )
                .bind(member_id)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(|e| DomainError::Internal(format!("회원 설정 초기화 실패: {e}")))?;

                (
                    Member {
                        id: member_id,
                        google_subject: identity.subject.clone(),
                        google_name: identity.name.clone(),
                        google_email: identity.email.clone(),
                        photo_url: identity.photo_url.clone(),
                        suspended: false,
                        withdrawn_at: None,
                    },
                    false,
                )
            }
            Some(row) => {
                let member_id: Uuid = row.get("id");
                let suspended: bool = row.get("suspended");
                let withdrawn_at: Option<DateTime<Utc>> = row.get("withdrawn_at");

                if let Some(w_at) = withdrawn_at {
                    if !is_retention_expired(w_at, now) {
                        // 30일 보관 중 재가입: 데이터 복구 확정 (정지 상태는 유지, DEC-114)
                        sqlx::query(
                            r#"
                            UPDATE members
                            SET google_name = $2, google_email = $3, photo_url = $4,
                                withdrawn_at = NULL, updated_at = $5
                            WHERE id = $1
                            "#,
                        )
                        .bind(member_id)
                        .bind(&identity.name)
                        .bind(&identity.email)
                        .bind(&identity.photo_url)
                        .bind(now)
                        .execute(&mut *tx)
                        .await
                        .map_err(|e| DomainError::Internal(format!("탈퇴 회원 복구 실패: {e}")))?;

                        (
                            Member {
                                id: member_id,
                                google_subject: identity.subject.clone(),
                                google_name: identity.name.clone(),
                                google_email: identity.email.clone(),
                                photo_url: identity.photo_url.clone(),
                                suspended,
                                withdrawn_at: None,
                            },
                            true,
                        )
                    } else {
                        // 30일 경과 후 재가입: 이전 데이터 정리 후 신규 가입과 동일 처리 (DEC-132)
                        sqlx::query("DELETE FROM drive_items WHERE owner_id = $1")
                            .bind(member_id)
                            .execute(&mut *tx)
                            .await
                            .map_err(|e| {
                                DomainError::Internal(format!("만료 데이터 정리 실패: {e}"))
                            })?;

                        sqlx::query(
                            r#"
                            INSERT INTO deletion_events (target_id, kind, occurred_at)
                            VALUES ($1, 'member_purged', $2)
                            "#,
                        )
                        .bind(member_id)
                        .bind(now)
                        .execute(&mut *tx)
                        .await
                        .map_err(|e| DomainError::Internal(format!("삭제 원장 기록 실패: {e}")))?;

                        sqlx::query(
                            r#"
                            UPDATE members
                            SET google_name = $2, google_email = $3, photo_url = $4,
                                suspended = FALSE, withdrawn_at = NULL, updated_at = $5
                            WHERE id = $1
                            "#,
                        )
                        .bind(member_id)
                        .bind(&identity.name)
                        .bind(&identity.email)
                        .bind(&identity.photo_url)
                        .bind(now)
                        .execute(&mut *tx)
                        .await
                        .map_err(|e| {
                            DomainError::Internal(format!("만료 회원 초기화 실패: {e}"))
                        })?;

                        sqlx::query(
                            r#"
                            INSERT INTO member_settings (member_id, display_name, language, theme, updated_at)
                            VALUES ($1, NULL, NULL, 'system', $2)
                            ON CONFLICT (member_id) DO UPDATE
                            SET display_name = NULL, language = NULL, theme = 'system', updated_at = $2
                            "#,
                        )
                        .bind(member_id)
                        .bind(now)
                        .execute(&mut *tx)
                        .await
                        .map_err(|e| DomainError::Internal(format!("만료 설정 초기화 실패: {e}")))?;

                        (
                            Member {
                                id: member_id,
                                google_subject: identity.subject.clone(),
                                google_name: identity.name.clone(),
                                google_email: identity.email.clone(),
                                photo_url: identity.photo_url.clone(),
                                suspended: false,
                                withdrawn_at: None,
                            },
                            false,
                        )
                    }
                } else {
                    sqlx::query(
                        r#"
                        UPDATE members
                        SET google_name = $2, google_email = $3, photo_url = $4, updated_at = $5
                        WHERE id = $1
                        "#,
                    )
                    .bind(member_id)
                    .bind(&identity.name)
                    .bind(&identity.email)
                    .bind(&identity.photo_url)
                    .bind(now)
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| DomainError::Internal(format!("회원 정보 갱신 실패: {e}")))?;

                    (
                        Member {
                            id: member_id,
                            google_subject: identity.subject.clone(),
                            google_name: identity.name.clone(),
                            google_email: identity.email.clone(),
                            photo_url: identity.photo_url.clone(),
                            suspended,
                            withdrawn_at: None,
                        },
                        false,
                    )
                }
            }
        };

        // 정지 회원은 복구 확정 후에도 세션 발급을 거부한다 (DEC-098, DEC-114)
        if member.suspended {
            tx.commit()
                .await
                .map_err(|e| DomainError::Internal(format!("트랜잭션 커밋 실패: {e}")))?;
            return Ok(CompleteLoginOutcome::Suspended { data_restored });
        }

        let session_id = Uuid::new_v4();
        sqlx::query(
            r#"
            INSERT INTO sessions (id, member_id, credential_digest, login_started_at, last_activity_at, data_restored, created_at)
            VALUES ($1, $2, $3, $4, $4, $5, $4)
            "#,
        )
        .bind(session_id)
        .bind(member.id)
        .bind(&credential_digest[..])
        .bind(now)
        .bind(data_restored)
        .execute(&mut *tx)
        .await
        .map_err(|e| DomainError::Internal(format!("세션 생성 실패: {e}")))?;

        tx.commit()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 커밋 실패: {e}")))?;

        Ok(CompleteLoginOutcome::Authenticated {
            session: SessionRecord {
                id: session_id,
                member_id: member.id,
                login_started_at: now,
                last_activity_at: now,
                data_restored,
            },
            raw_session_token: raw_session_token.to_string(),
            member: Box::new(member),
            data_restored,
        })
    }

    async fn find_session_by_digest(
        &self,
        credential_digest: &[u8; 32],
    ) -> Result<Option<ActiveSessionContext>, DomainError> {
        let row = sqlx::query(
            r#"
            SELECT
                s.id AS session_id,
                s.member_id,
                s.login_started_at,
                s.last_activity_at,
                s.data_restored,
                m.google_subject,
                m.google_name,
                m.google_email,
                m.photo_url,
                m.suspended,
                m.withdrawn_at,
                ms.display_name,
                ms.language,
                COALESCE(ms.theme, 'system') AS theme
            FROM sessions s
            JOIN members m ON m.id = s.member_id
            LEFT JOIN member_settings ms ON ms.member_id = m.id
            WHERE s.credential_digest = $1
            "#,
        )
        .bind(&credential_digest[..])
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| DomainError::Internal(format!("세션 조회 실패: {e}")))?;

        let Some(row) = row else {
            return Ok(None);
        };

        let member_id: Uuid = row.get("member_id");
        let lang_opt: Option<String> = row.get("language");
        let language = match lang_opt {
            Some(ref s) => Some(Language::parse(s)?),
            None => None,
        };
        let theme_raw: String = row.get("theme");
        let theme = Theme::parse(&theme_raw)?;

        Ok(Some(ActiveSessionContext {
            session: SessionRecord {
                id: row.get("session_id"),
                member_id,
                login_started_at: row.get("login_started_at"),
                last_activity_at: row.get("last_activity_at"),
                data_restored: row.get("data_restored"),
            },
            member: Member {
                id: member_id,
                google_subject: row.get("google_subject"),
                google_name: row.get("google_name"),
                google_email: row.get("google_email"),
                photo_url: row.get("photo_url"),
                suspended: row.get("suspended"),
                withdrawn_at: row.get("withdrawn_at"),
            },
            settings: MemberSettings {
                member_id,
                display_name: row.get("display_name"),
                language,
                theme,
            },
            is_admin: false,
        }))
    }

    async fn touch_session_activity(
        &self,
        session_id: Uuid,
        now: DateTime<Utc>,
    ) -> Result<(), DomainError> {
        sqlx::query(
            "UPDATE sessions SET last_activity_at = GREATEST(last_activity_at, $2) WHERE id = $1",
        )
        .bind(session_id)
        .bind(now)
        .execute(&self.pool)
        .await
        .map_err(|e| DomainError::Internal(format!("세션 활동 시각 갱신 실패: {e}")))?;
        Ok(())
    }

    async fn rotate_session_credential(
        &self,
        session_id: Uuid,
        current_digest: &[u8; 32],
        new_digest: &[u8; 32],
        now: DateTime<Utc>,
    ) -> Result<RotateSessionResult, DomainError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 시작 실패: {e}")))?;

        let row = sqlx::query(
            r#"
            SELECT
                s.id, s.member_id, s.login_started_at, s.last_activity_at, s.data_restored,
                m.suspended, m.withdrawn_at
            FROM sessions s
            JOIN members m ON m.id = s.member_id
            WHERE s.id = $1 AND s.credential_digest = $2
            FOR UPDATE OF s, m
            "#,
        )
        .bind(session_id)
        .bind(&current_digest[..])
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| DomainError::Internal(format!("세션 갱신 조회 실패: {e}")))?;

        let Some(row) = row else {
            tx.rollback().await.ok();
            return Ok(RotateSessionResult::Expired);
        };

        let member_id: Uuid = row.get("member_id");
        let login_started_at: DateTime<Utc> = row.get("login_started_at");
        let last_activity_at: DateTime<Utc> = row.get("last_activity_at");
        let data_restored: bool = row.get("data_restored");
        let suspended: bool = row.get("suspended");
        let withdrawn_at: Option<DateTime<Utc>> = row.get("withdrawn_at");

        if withdrawn_at.is_some() || is_session_expired(login_started_at, last_activity_at, now) {
            sqlx::query("DELETE FROM sessions WHERE id = $1")
                .bind(session_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| DomainError::Internal(format!("만료 세션 폐기 실패: {e}")))?;
            tx.commit()
                .await
                .map_err(|e| DomainError::Internal(format!("트랜잭션 커밋 실패: {e}")))?;
            return Ok(RotateSessionResult::Expired);
        }

        if suspended {
            // 정지 상태 갱신 시 현재 세션 폐기 + 백채널 로그아웃 등록 (09-auth §3)
            sqlx::query("DELETE FROM sessions WHERE id = $1")
                .bind(session_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| DomainError::Internal(format!("정지 세션 폐기 실패: {e}")))?;
            enqueue_backchannel_logout(&mut tx, session_id, now).await?;
            tx.commit()
                .await
                .map_err(|e| DomainError::Internal(format!("트랜잭션 커밋 실패: {e}")))?;
            return Ok(RotateSessionResult::Suspended);
        }

        sqlx::query("UPDATE sessions SET credential_digest = $2 WHERE id = $1")
            .bind(session_id)
            .bind(&new_digest[..])
            .execute(&mut *tx)
            .await
            .map_err(|e| DomainError::Internal(format!("세션 자격 회전 실패: {e}")))?;

        tx.commit()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 커밋 실패: {e}")))?;

        Ok(RotateSessionResult::Rotated(SessionRecord {
            id: session_id,
            member_id,
            login_started_at,
            last_activity_at,
            data_restored,
        }))
    }

    async fn revoke_session_and_enqueue_backchannel(
        &self,
        session_id: Uuid,
        now: DateTime<Utc>,
    ) -> Result<(), DomainError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 시작 실패: {e}")))?;

        sqlx::query("DELETE FROM sessions WHERE id = $1")
            .bind(session_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| DomainError::Internal(format!("세션 폐기 실패: {e}")))?;

        enqueue_backchannel_logout(&mut tx, session_id, now).await?;

        tx.commit()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 커밋 실패: {e}")))?;
        Ok(())
    }
}

async fn enqueue_backchannel_logout(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    sid: Uuid,
    now: DateTime<Utc>,
) -> Result<(), DomainError> {
    let client_ids: Vec<String> = sqlx::query_scalar("SELECT client_id FROM oidc_clients")
        .fetch_all(&mut **tx)
        .await
        .map_err(|e| DomainError::Internal(format!("OIDC 클라이언트 조회 실패: {e}")))?;

    for client_id in client_ids {
        sqlx::query(
            r#"
            INSERT INTO oidc_logout_deliveries (id, client_id, sid, created_at, next_attempt_at, delivered_at)
            VALUES ($1, $2, $3, $4, $4, NULL)
            ON CONFLICT (client_id, sid) DO NOTHING
            "#,
        )
        .bind(Uuid::new_v4())
        .bind(client_id)
        .bind(sid)
        .bind(now)
        .execute(&mut **tx)
        .await
        .map_err(|e| DomainError::Internal(format!("백채널 로그아웃 등록 실패: {e}")))?;
    }
    Ok(())
}
