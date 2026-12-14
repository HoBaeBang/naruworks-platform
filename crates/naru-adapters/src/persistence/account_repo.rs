use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use naru_core::application::ports::{AccountRepository, ProfileData, UpdateProfileCommand};
use naru_core::domain::auth::{Language, Member, MemberSettings, Theme};
use naru_core::domain::error::DomainError;

pub struct PgAccountRepository {
    pool: PgPool,
}

impl PgAccountRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl AccountRepository for PgAccountRepository {
    async fn get_profile(
        &self,
        member_id: Uuid,
        is_admin: bool,
    ) -> Result<ProfileData, DomainError> {
        let row = sqlx::query(
            r#"
            SELECT
                m.id, m.google_subject, m.google_name, m.google_email, m.photo_url,
                m.suspended, m.withdrawn_at,
                ms.display_name, ms.language, COALESCE(ms.theme, 'system') AS theme
            FROM members m
            LEFT JOIN member_settings ms ON ms.member_id = m.id
            WHERE m.id = $1 AND m.withdrawn_at IS NULL
            "#,
        )
        .bind(member_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| DomainError::Internal(format!("프로필 조회 실패: {e}")))?;

        let Some(row) = row else {
            return Err(DomainError::NotFound {
                code: "MEMBER_NOT_FOUND",
                message: "회원 정보를 찾을 수 없습니다.".to_string(),
            });
        };

        let drive_used_bytes: i64 = sqlx::query_scalar(
            r#"
            SELECT COALESCE(SUM(COALESCE(doc.size_bytes,fr.size_bytes)), 0)::BIGINT
            FROM drive_items di
            JOIN drive_files df ON df.item_id = di.id
            LEFT JOIN file_revisions fr ON fr.id = df.current_revision_id LEFT JOIN docs_drive_entries doc ON doc.file_id = di.id
            WHERE di.owner_id = $1
            "#,
        )
        .bind(member_id)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| DomainError::Internal(format!("드라이브 사용량 조회 실패: {e}")))?;

        let lang_raw: Option<String> = row.get("language");
        let language = match lang_raw {
            Some(ref s) => Some(Language::parse(s)?),
            None => None,
        };
        let theme_raw: String = row.get("theme");
        let theme = Theme::parse(&theme_raw)?;

        Ok(ProfileData {
            member: Member {
                id: row.get("id"),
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
            drive_used_bytes,
            is_admin,
        })
    }

    async fn update_profile(
        &self,
        member_id: Uuid,
        cmd: UpdateProfileCommand,
        is_admin: bool,
        now: DateTime<Utc>,
    ) -> Result<ProfileData, DomainError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 시작 실패: {e}")))?;

        // 설정 행이 없다면 먼저 생성 (백업 복원 계정 등 방어)
        sqlx::query(
            r#"
            INSERT INTO member_settings (member_id, display_name, language, theme, updated_at)
            VALUES ($1, NULL, NULL, 'system', $2)
            ON CONFLICT (member_id) DO NOTHING
            "#,
        )
        .bind(member_id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(|e| DomainError::Internal(format!("회원 설정 준비 실패: {e}")))?;

        if let Some(ref display_name) = cmd.display_name {
            // 워커 실행 전에도 만료된 이름은 사용할 수 있다. 복구와 같은 회원 잠금을 쓴다.
            sqlx::query(
                "UPDATE member_settings SET display_name=NULL
                WHERE display_name=$1 AND member_id IN (
                    SELECT m.id FROM members m JOIN member_settings s ON s.member_id=m.id
                    WHERE s.display_name=$1 AND m.withdrawn_at < $2 FOR UPDATE OF m)",
            )
            .bind(display_name)
            .bind(naru_core::domain::retention::expired_before(now))
            .execute(&mut *tx)
            .await
            .map_err(|_| DomainError::Internal("만료된 표시 이름 해제 실패".into()))?;
            let res = sqlx::query(
                "UPDATE member_settings SET display_name = $2, updated_at = $3 WHERE member_id = $1",
            )
            .bind(member_id)
            .bind(display_name)
            .bind(now)
            .execute(&mut *tx)
            .await;

            if let Err(err) = res {
                if let sqlx::Error::Database(db_err) = &err
                    && db_err.code().as_deref() == Some("23505")
                {
                    return Err(DomainError::Conflict {
                        code: "DISPLAY_NAME_TAKEN",
                        message: "이미 사용 중이거나 보관 예약된 표시 이름입니다.".to_string(),
                    });
                }
                return Err(DomainError::Internal(format!("표시 이름 저장 실패: {err}")));
            }
        }

        if let Some(lang) = cmd.language {
            sqlx::query(
                "UPDATE member_settings SET language = $2, updated_at = $3 WHERE member_id = $1",
            )
            .bind(member_id)
            .bind(lang.as_str())
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(|e| DomainError::Internal(format!("언어 설정 저장 실패: {e}")))?;
        }

        if let Some(theme) = cmd.theme {
            sqlx::query(
                "UPDATE member_settings SET theme = $2, updated_at = $3 WHERE member_id = $1",
            )
            .bind(member_id)
            .bind(theme.as_str())
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(|e| DomainError::Internal(format!("테마 설정 저장 실패: {e}")))?;
        }

        tx.commit()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 커밋 실패: {e}")))?;

        self.get_profile(member_id, is_admin).await
    }

    async fn withdraw_member(
        &self,
        member_id: Uuid,
        now: DateTime<Utc>,
    ) -> Result<(), DomainError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 시작 실패: {e}")))?;

        let updated = sqlx::query(
            r#"
            UPDATE members
            SET withdrawn_at = $2, updated_at = $2
            WHERE id = $1 AND withdrawn_at IS NULL
            "#,
        )
        .bind(member_id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(|e| DomainError::Internal(format!("회원 탈퇴 처리 실패: {e}")))?;

        if updated.rows_affected() == 0 {
            return Err(DomainError::Conflict {
                code: "ALREADY_WITHDRAWN",
                message: "이미 탈퇴 처리된 계정입니다.".to_string(),
            });
        }

        // 모든 세션 폐기 + OIDC 백채널 로그아웃 등록
        let session_ids: Vec<Uuid> =
            sqlx::query_scalar("DELETE FROM sessions WHERE member_id = $1 RETURNING id")
                .bind(member_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(|e| DomainError::Internal(format!("탈퇴 세션 폐기 실패: {e}")))?;

        let client_ids: Vec<String> = sqlx::query_scalar("SELECT client_id FROM oidc_clients")
            .fetch_all(&mut *tx)
            .await
            .map_err(|e| DomainError::Internal(format!("OIDC 클라이언트 조회 실패: {e}")))?;

        for sid in session_ids {
            for client_id in &client_ids {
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
                .execute(&mut *tx)
                .await
                .map_err(|e| DomainError::Internal(format!("탈퇴 백채널 등록 실패: {e}")))?;
            }
        }

        // 타인에게서 받은 공유는 탈퇴 즉시 회수하며 재가입 시 복구하지 않는다 (DEC-099, DEC-114)
        sqlx::query("DELETE FROM member_file_shares WHERE grantee_member_id = $1")
            .bind(member_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| DomainError::Internal(format!("받은 공유 회수 실패: {e}")))?;

        tx.commit()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 커밋 실패: {e}")))?;
        Ok(())
    }
}
