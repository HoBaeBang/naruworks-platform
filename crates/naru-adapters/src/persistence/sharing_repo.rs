use std::collections::HashSet;

use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use naru_core::application::ports::{RawPublicLinkRow, SaveRevisionCommand, SharingRepository};
use naru_core::domain::drive::{DriveItemKind, DriveItemSummary};
use naru_core::domain::error::DomainError;
use naru_core::domain::retention::is_retention_expired;
use naru_core::domain::sharing::{
    EditableFileMeta, FILE_REVISION_RETENTION_DAYS, FileRevisionSummary, MAX_FILE_REVISIONS,
    MemberFileShareRecord, MemberGrant, PublicLinkAccessInfo, ReviewAccess, SaveRevisionOutcome,
    ShareRecipientInfo, ShareRole, SharedWithMeItem, SharedWithMePage, resolve_conflict_copy_name,
};

fn share_error(_: sqlx::Error) -> DomainError {
    DomainError::Internal("회원 공유를 저장하지 못했습니다.".into())
}

pub struct PgSharingRepository {
    pool: PgPool,
}

impl PgSharingRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub(super) async fn store_grant(
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        file_id: Uuid,
        grantee_member_id: Uuid,
        grant: MemberGrant,
        now: DateTime<Utc>,
    ) -> Result<(), DomainError> {
        let MemberGrant {
            role,
            download_allowed,
            review,
        } = grant;
        sqlx::query(
            r#"
            INSERT INTO member_file_shares (file_id, grantee_member_id, role, download_allowed, created_at, updated_at, comment_allowed, suggestion_allowed)
            VALUES ($1, $2, $3, $4, $5, $5, $6, $7)
            ON CONFLICT (file_id, grantee_member_id)
            DO UPDATE SET
                role = EXCLUDED.role,
                download_allowed = EXCLUDED.download_allowed,
                comment_allowed = EXCLUDED.comment_allowed,
                suggestion_allowed = EXCLUDED.suggestion_allowed,
                updated_at = EXCLUDED.updated_at
            "#,
        )
        .bind(file_id)
        .bind(grantee_member_id)
        .bind(role.as_str())
        .bind(download_allowed)
        .bind(now).bind(review.comment).bind(review.suggestion)
        .execute(&mut **tx)
        .await
        .map_err(share_error)?;
        Ok(())
    }

    async fn is_item_active_chain(&self, item_id: Uuid) -> Result<bool, DomainError> {
        let active: Option<bool> = sqlx::query_scalar(
            r#"
            WITH RECURSIVE chain AS (
                SELECT id, parent_id, trashed_at
                FROM drive_items
                WHERE id = $1
                UNION ALL
                SELECT d.id, d.parent_id, d.trashed_at
                FROM drive_items d
                JOIN chain c ON d.id = c.parent_id
            )
            SELECT BOOL_AND(trashed_at IS NULL) FROM chain
            "#,
        )
        .bind(item_id)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| DomainError::Internal(format!("항목 활성 체인 조회 실패: {e}")))?;
        Ok(active == Some(true))
    }

    pub(super) async fn is_item_active_chain_tx(
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        item_id: Uuid,
    ) -> Result<bool, DomainError> {
        let active: Option<bool> = sqlx::query_scalar(
            r#"
            WITH RECURSIVE chain AS (
                SELECT id, parent_id, trashed_at
                FROM drive_items
                WHERE id = $1
                UNION ALL
                SELECT d.id, d.parent_id, d.trashed_at
                FROM drive_items d
                JOIN chain c ON d.id = c.parent_id
            )
            SELECT BOOL_AND(trashed_at IS NULL) FROM chain
            "#,
        )
        .bind(item_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| DomainError::Internal(format!("항목 활성 체인 조회 실패: {e}")))?;
        Ok(active == Some(true))
    }

    async fn verify_owned_active_file(
        &self,
        owner_id: Uuid,
        file_id: Uuid,
    ) -> Result<(), DomainError> {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM drive_items WHERE id = $1 AND owner_id = $2 AND kind = 'file' AND trashed_at IS NULL)",
        )
        .bind(file_id)
        .bind(owner_id)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| DomainError::Internal(format!("파일 소유권 확인 실패: {e}")))?;

        if !exists || !self.is_item_active_chain(file_id).await? {
            return Err(DomainError::NotFound {
                code: "FILE_NOT_FOUND",
                message: "요청한 파일을 찾을 수 없습니다.".to_string(),
            });
        }
        Ok(())
    }

    async fn fetch_active_sibling_names(
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        owner_id: Uuid,
        parent_id: Option<Uuid>,
    ) -> Result<HashSet<String>, DomainError> {
        let rows: Vec<String> = match parent_id {
            None => {
                sqlx::query_scalar(
                    "SELECT name FROM drive_items WHERE owner_id = $1 AND parent_id IS NULL AND trashed_at IS NULL",
                )
                .bind(owner_id)
                .fetch_all(&mut **tx)
                .await
            }
            Some(pid) => {
                sqlx::query_scalar(
                    "SELECT name FROM drive_items WHERE owner_id = $1 AND parent_id = $2 AND trashed_at IS NULL",
                )
                .bind(owner_id)
                .bind(pid)
                .fetch_all(&mut **tx)
                .await
            }
        }
        .map_err(|e| DomainError::Internal(format!("형제 항목 조회 실패: {e}")))?;
        Ok(rows.into_iter().collect())
    }
}

fn parse_offset_cursor(cursor: Option<&str>) -> Result<i64, DomainError> {
    match cursor {
        None | Some("") => Ok(0),
        Some(raw) => raw
            .parse::<i64>()
            .map_err(|_| DomainError::InvalidRequest {
                code: "INVALID_CURSOR",
                message: "유효하지 않은 커서 값입니다.".to_string(),
            })
            .and_then(|v| {
                if v < 0 {
                    Err(DomainError::InvalidRequest {
                        code: "INVALID_CURSOR",
                        message: "유효하지 않은 커서 값입니다.".to_string(),
                    })
                } else {
                    Ok(v)
                }
            }),
    }
}

fn public_link_unavailable() -> DomainError {
    DomainError::NotFound {
        code: "PUBLIC_LINK_UNAVAILABLE",
        message: "열 수 없는 링크입니다.".to_string(),
    }
}

#[async_trait]
impl SharingRepository for PgSharingRepository {
    async fn lookup_share_recipient(
        &self,
        owner_id: Uuid,
        file_id: Uuid,
        normalized_email: &str,
    ) -> Result<ShareRecipientInfo, DomainError> {
        self.verify_owned_active_file(owner_id, file_id).await?;

        let row = sqlx::query(
            r#"
            SELECT
                m.id,
                COALESCE(ms.display_name, m.google_name) AS effective_name,
                m.google_email,
                m.photo_url
            FROM members m
            LEFT JOIN member_settings ms ON ms.member_id = m.id
            WHERE lower(m.google_email) = $1
              AND m.withdrawn_at IS NULL
              AND m.suspended = FALSE
            "#,
        )
        .bind(normalized_email)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| DomainError::Internal(format!("공유 대상 회원 조회 실패: {e}")))?;

        let Some(row) = row else {
            return Err(DomainError::NotFound {
                code: "RECIPIENT_NOT_FOUND",
                message: "해당 이메일의 활동 회원을 찾을 수 없습니다.".to_string(),
            });
        };

        let member_id: Uuid = row.get("id");
        if member_id == owner_id {
            return Err(DomainError::Unprocessable {
                code: "CANNOT_SHARE_WITH_SELF",
                message: "본인에게는 파일을 공유할 수 없습니다.".to_string(),
            });
        }

        Ok(ShareRecipientInfo {
            member_id,
            effective_name: row.get("effective_name"),
            email: row.get("google_email"),
            photo_url: row.get("photo_url"),
        })
    }

    async fn list_file_shares(
        &self,
        owner_id: Uuid,
        file_id: Uuid,
    ) -> Result<Vec<MemberFileShareRecord>, DomainError> {
        self.verify_owned_active_file(owner_id, file_id).await?;

        let rows = sqlx::query(
            r#"
            SELECT
                mfs.file_id,
                mfs.grantee_member_id,
                mfs.role,
                mfs.download_allowed, mfs.comment_allowed, mfs.suggestion_allowed,
                mfs.updated_at,
                COALESCE(ms.display_name, m.google_name) AS effective_name,
                m.google_email,
                m.photo_url
            FROM member_file_shares mfs
            JOIN members m ON m.id = mfs.grantee_member_id
            LEFT JOIN member_settings ms ON ms.member_id = m.id
            WHERE mfs.file_id = $1
              AND m.withdrawn_at IS NULL
            ORDER BY mfs.created_at ASC, mfs.grantee_member_id ASC
            "#,
        )
        .bind(file_id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| DomainError::Internal(format!("파일 공유 목록 조회 실패: {e}")))?;

        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let role_str: String = row.get("role");
            out.push(MemberFileShareRecord {
                file_id: row.get("file_id"),
                grantee_member_id: row.get("grantee_member_id"),
                effective_name: row.get("effective_name"),
                email: row.get("google_email"),
                photo_url: row.get("photo_url"),
                role: ShareRole::parse(&role_str)?,
                download_allowed: row.get("download_allowed"),
                review: ReviewAccess {
                    comment: row.get("comment_allowed"),
                    suggestion: row.get("suggestion_allowed"),
                },
                updated_at: row.get("updated_at"),
            });
        }
        Ok(out)
    }

    async fn set_file_share(
        &self,
        owner_id: Uuid,
        file_id: Uuid,
        grantee_member_id: Uuid,
        grant: MemberGrant,
        now: DateTime<Utc>,
    ) -> Result<MemberFileShareRecord, DomainError> {
        let MemberGrant {
            role,
            download_allowed,
            review,
        } = grant;
        let mut tx = self.pool.begin().await.map_err(share_error)?;
        let file = sqlx::query(
            "SELECT i.id FROM drive_items i JOIN members m ON m.id=i.owner_id
            WHERE i.id=$1 AND i.owner_id=$2 AND i.kind='file' AND i.trashed_at IS NULL
            AND NOT m.suspended AND m.withdrawn_at IS NULL FOR SHARE OF i,m",
        )
        .bind(file_id)
        .bind(owner_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(share_error)?;
        if file.is_none() || !Self::is_item_active_chain_tx(&mut tx, file_id).await? {
            return Err(DomainError::NotFound {
                code: "FILE_NOT_FOUND",
                message: "요청한 파일을 찾을 수 없습니다.".into(),
            });
        }
        if review != ReviewAccess::default() {
            // 드라이브의 일반 공유·회수는 문서 서비스 노출과 독립적으로 동작한다.
            sqlx::query(
                "SELECT d.id FROM docs_documents d
                JOIN services svc ON svc.slug='naru-docs' AND svc.kind='native' AND svc.visible
                WHERE d.file_id=$1 AND d.schema_version=1 FOR SHARE OF svc",
            )
            .bind(file_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(share_error)?
            .ok_or_else(|| DomainError::Unprocessable {
                code: "INVALID_REVIEW_ACCESS",
                message: "열 수 있는 나루닥스 문서에서만 댓글·제안 권한을 설정할 수 있습니다."
                    .into(),
            })?;
        }

        let grantee = sqlx::query(
            r#"
            SELECT
                m.id,
                COALESCE(ms.display_name, m.google_name) AS effective_name,
                m.google_email,
                m.photo_url
            FROM members m
            LEFT JOIN member_settings ms ON ms.member_id = m.id
            WHERE m.id = $1 AND m.withdrawn_at IS NULL AND m.suspended = FALSE FOR SHARE OF m
            "#,
        )
        .bind(grantee_member_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| DomainError::Internal(format!("공유 대상 확인 실패: {e}")))?;

        let Some(grantee) = grantee else {
            return Err(DomainError::NotFound {
                code: "RECIPIENT_NOT_FOUND",
                message: "공유할 활동 회원을 찾을 수 없습니다.".to_string(),
            });
        };

        Self::store_grant(&mut tx, file_id, grantee_member_id, grant, now).await?;
        tx.commit().await.map_err(share_error)?;
        Ok(MemberFileShareRecord {
            file_id,
            grantee_member_id,
            effective_name: grantee.get("effective_name"),
            email: grantee.get("google_email"),
            photo_url: grantee.get("photo_url"),
            role,
            download_allowed,
            review,
            updated_at: now,
        })
    }

    async fn delete_file_share(
        &self,
        owner_id: Uuid,
        file_id: Uuid,
        grantee_member_id: Uuid,
    ) -> Result<(), DomainError> {
        self.verify_owned_active_file(owner_id, file_id).await?;

        let res = sqlx::query(
            "DELETE FROM member_file_shares WHERE file_id = $1 AND grantee_member_id = $2",
        )
        .bind(file_id)
        .bind(grantee_member_id)
        .execute(&self.pool)
        .await
        .map_err(|e| DomainError::Internal(format!("회원 공유 해제 실패: {e}")))?;

        if res.rows_affected() == 0 {
            return Err(DomainError::NotFound {
                code: "SHARE_NOT_FOUND",
                message: "해제할 공유 대상을 찾을 수 없습니다.".to_string(),
            });
        }
        Ok(())
    }

    async fn list_shared_with_me(
        &self,
        member_id: Uuid,
        cursor: Option<&str>,
        limit: i64,
        now: DateTime<Utc>,
    ) -> Result<SharedWithMePage, DomainError> {
        let offset = parse_offset_cursor(cursor)?;

        let rows = sqlx::query(
            r#"
            SELECT
                di.id AS file_id,
                di.name,
                di.updated_at,
                df.mime_type,
                df.is_litpage_doc,
                df.thumbnail_status,
                doc.document_id, COALESCE(doc.size_bytes,fr.size_bytes) AS size_bytes,
                mfs.role,
                mfs.download_allowed,
                owner.withdrawn_at AS owner_withdrawn_at,
                COALESCE(owner_ms.display_name, owner.google_name) AS owner_name,
                owner.google_email AS owner_email
            FROM member_file_shares mfs
            JOIN drive_items di ON di.id = mfs.file_id
            JOIN drive_files df ON df.item_id = di.id
            LEFT JOIN file_revisions fr ON fr.id = df.current_revision_id
            LEFT JOIN docs_drive_entries doc ON doc.file_id=di.id
            JOIN members owner ON owner.id = di.owner_id
            LEFT JOIN member_settings owner_ms ON owner_ms.member_id = owner.id
            WHERE mfs.grantee_member_id = $1 AND (fr.id IS NOT NULL OR doc.document_id IS NOT NULL)
              AND di.kind = 'file'
              AND di.trashed_at IS NULL
            ORDER BY di.updated_at DESC, di.id ASC
            "#,
        )
        .bind(member_id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| DomainError::Internal(format!("공유받은 파일 목록 조회 실패: {e}")))?;

        let mut active_items = Vec::new();
        for row in rows {
            let file_id: Uuid = row.get("file_id");
            let owner_withdrawn_at: Option<DateTime<Utc>> = row.get("owner_withdrawn_at");

            // 소유자 탈퇴 30일 경과 시 노출 제외
            if let Some(w_at) = owner_withdrawn_at
                && is_retention_expired(w_at, now)
            {
                continue;
            }
            // 조상 폴더 중 하나라도 휴지통에 있으면 공유 즉시 차단 (DEC-130)
            if !self.is_item_active_chain(file_id).await? {
                continue;
            }

            let stored_role = ShareRole::parse(row.get::<String, _>("role").as_str())?;
            let stored_download: bool = row.get("download_allowed");
            let owner_withdrawn = owner_withdrawn_at.is_some();

            // 소유자 탈퇴 보관 중에는 공유받은 사람은 보기 전용(편집·다운로드 차단, DEC-111)
            let effective_role = if owner_withdrawn {
                ShareRole::View
            } else {
                stored_role
            };
            let can_edit = !owner_withdrawn && stored_role == ShareRole::Edit;
            let download_allowed =
                !owner_withdrawn && (stored_role == ShareRole::Edit || stored_download);

            active_items.push(SharedWithMeItem {
                retained_view: owner_withdrawn
                    && row.get::<Option<Uuid>, _>("document_id").is_some(),
                document_id: row.get("document_id"),
                file_id,
                name: row.get("name"),
                mime_type: row.get("mime_type"),
                size_bytes: row.get("size_bytes"),
                is_litpage_doc: row.get("is_litpage_doc"),
                thumbnail_status: row.get("thumbnail_status"),
                owner_name: row.get("owner_name"),
                owner_email: row.get("owner_email"),
                role: stored_role,
                effective_role,
                download_allowed,
                can_edit,
                updated_at: row.get("updated_at"),
            });
        }

        let start = offset as usize;
        let end = (start + limit as usize).min(active_items.len());
        let has_more = end < active_items.len();
        let page_items = if start < active_items.len() {
            active_items[start..end].to_vec()
        } else {
            Vec::new()
        };

        Ok(SharedWithMePage {
            items: page_items,
            next_cursor: if has_more {
                Some(end.to_string())
            } else {
                None
            },
        })
    }

    async fn get_editable_file_meta(
        &self,
        requester_id: Uuid,
        file_id: Uuid,
    ) -> Result<EditableFileMeta, DomainError> {
        let row = sqlx::query(
            r#"
            SELECT
                di.id AS file_id,
                di.owner_id,
                di.parent_id,
                di.name,
                di.updated_at,
                df.mime_type,
                df.current_revision_id,
                fr.revision_no,
                fr.object_key,
                fr.size_bytes,
                fr.sha256,
                owner.withdrawn_at AS owner_withdrawn_at,
                mfs.role AS share_role
            FROM drive_items di
            JOIN drive_files df ON df.item_id = di.id
            JOIN file_revisions fr ON fr.id = df.current_revision_id
            JOIN members owner ON owner.id = di.owner_id
            LEFT JOIN member_file_shares mfs
                ON mfs.file_id = di.id AND mfs.grantee_member_id = $2
            WHERE di.id = $1 AND di.kind = 'file'
                AND NOT EXISTS (SELECT 1 FROM docs_documents d WHERE d.file_id = di.id)
            "#,
        )
        .bind(file_id)
        .bind(requester_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| DomainError::Internal(format!("편집 대상 파일 조회 실패: {e}")))?;

        let Some(row) = row else {
            return Err(DomainError::NotFound {
                code: "FILE_NOT_FOUND",
                message: "요청한 파일을 찾을 수 없습니다.".to_string(),
            });
        };

        if !self.is_item_active_chain(file_id).await? {
            return Err(DomainError::NotFound {
                code: "FILE_NOT_FOUND",
                message: "요청한 파일을 찾을 수 없습니다.".to_string(),
            });
        }

        let owner_id: Uuid = row.get("owner_id");
        let owner_withdrawn_at: Option<DateTime<Utc>> = row.get("owner_withdrawn_at");
        let share_role: Option<String> = row.get("share_role");

        if owner_id != requester_id {
            let Some(role) = share_role else {
                return Err(DomainError::NotFound {
                    code: "FILE_NOT_FOUND",
                    message: "요청한 파일을 찾을 수 없습니다.".to_string(),
                });
            };
            if owner_withdrawn_at.is_some() {
                return Err(DomainError::Forbidden {
                    code: "EDIT_FORBIDDEN",
                    message: "소유자 탈퇴 보관 중인 파일은 편집할 수 없습니다.".to_string(),
                });
            }
            if role != "edit" {
                return Err(DomainError::Forbidden {
                    code: "EDIT_FORBIDDEN",
                    message: "편집 권한이 없는 파일입니다.".to_string(),
                });
            }
        } else if owner_withdrawn_at.is_some() {
            return Err(DomainError::Forbidden {
                code: "EDIT_FORBIDDEN",
                message: "탈퇴한 계정의 파일은 편집할 수 없습니다.".to_string(),
            });
        }

        Ok(EditableFileMeta {
            file_id: row.get("file_id"),
            owner_id,
            parent_id: row.get("parent_id"),
            name: row.get("name"),
            mime_type: row.get("mime_type"),
            current_revision_id: row.get("current_revision_id"),
            revision_no: row.get("revision_no"),
            object_key: row.get("object_key"),
            size_bytes: row.get("size_bytes"),
            sha256: row.get("sha256"),
            updated_at: row.get("updated_at"),
        })
    }

    async fn list_file_revisions(
        &self,
        requester_id: Uuid,
        file_id: Uuid,
        now: DateTime<Utc>,
    ) -> Result<Vec<FileRevisionSummary>, DomainError> {
        // 보기 권한 이상(소유자 또는 공유 수신자)이면 버전 이력 조회 가능
        let _ = self
            .get_member_view_descriptor(requester_id, file_id, now)
            .await?;

        let cutoff = now - Duration::days(FILE_REVISION_RETENTION_DAYS);
        let rows = sqlx::query(
            r#"
            SELECT fr.id, fr.revision_no, fr.size_bytes, fr.sha256, fr.created_by, fr.created_at
            FROM file_revisions fr
            JOIN drive_files df ON df.item_id = fr.file_id
            WHERE fr.file_id = $1
              AND (fr.id = df.current_revision_id OR fr.created_at >= $2)
            ORDER BY fr.revision_no DESC
            LIMIT $3
            "#,
        )
        .bind(file_id)
        .bind(cutoff)
        .bind(MAX_FILE_REVISIONS as i64)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| DomainError::Internal(format!("파일 버전 목록 조회 실패: {e}")))?;

        Ok(rows
            .into_iter()
            .map(|r| FileRevisionSummary {
                id: r.get("id"),
                revision_no: r.get("revision_no"),
                size_bytes: r.get("size_bytes"),
                sha256: r.get("sha256"),
                created_by: r.get("created_by"),
                created_at: r.get("created_at"),
            })
            .collect())
    }

    async fn stage_revision_object(
        &self,
        owner_id: Uuid,
        object_id: Uuid,
    ) -> Result<(), DomainError> {
        sqlx::query(
            "INSERT INTO drive_revision_cleanup(owner_id, object_id, staged, due_at)
                     VALUES ($1, $2, TRUE, now() + interval '1 hour')",
        )
        .bind(owner_id)
        .bind(object_id)
        .execute(&self.pool)
        .await
        .map_err(|_| DomainError::Internal("새 버전 객체 등록 실패".into()))?;
        Ok(())
    }

    async fn save_revision_or_conflict_copy(
        &self,
        cmd: SaveRevisionCommand,
        now: DateTime<Utc>,
    ) -> Result<SaveRevisionOutcome, DomainError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| DomainError::Internal(format!("트랜잭션 시작 실패: {e}")))?;

        let row = sqlx::query(
            r#"
            SELECT
                di.id AS file_id,
                di.owner_id,
                di.parent_id,
                di.name,
                df.mime_type,
                df.is_litpage_doc,
                df.current_revision_id,
                owner.withdrawn_at AS owner_withdrawn_at,
                mfs.role AS share_role,
                (
                    EXISTS (SELECT 1 FROM member_file_shares s WHERE s.file_id = di.id)
                    OR EXISTS (SELECT 1 FROM public_file_links p WHERE p.file_id = di.id AND p.enabled = TRUE)
                ) AS shared
            FROM drive_items di
            JOIN drive_files df ON df.item_id = di.id
            JOIN members owner ON owner.id = di.owner_id
            LEFT JOIN member_file_shares mfs
                ON mfs.file_id = di.id AND mfs.grantee_member_id = $2
            WHERE di.id = $1 AND di.kind = 'file'
                AND NOT EXISTS (SELECT 1 FROM docs_documents d WHERE d.file_id = di.id)
            FOR UPDATE OF di, df
            "#,
        )
        .bind(cmd.file_id)
        .bind(cmd.requester_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| DomainError::Internal(format!("파일 잠금 조회 실패: {e}")))?;

        let Some(row) = row else {
            return Err(DomainError::NotFound {
                code: "FILE_NOT_FOUND",
                message: "요청한 파일을 찾을 수 없습니다.".to_string(),
            });
        };

        if !Self::is_item_active_chain_tx(&mut tx, cmd.file_id).await? {
            return Err(DomainError::NotFound {
                code: "FILE_NOT_FOUND",
                message: "요청한 파일을 찾을 수 없습니다.".to_string(),
            });
        }

        let owner_id: Uuid = row.get("owner_id");
        let owner_withdrawn_at: Option<DateTime<Utc>> = row.get("owner_withdrawn_at");
        let share_role: Option<String> = row.get("share_role");

        if owner_id != cmd.requester_id {
            let Some(role) = share_role else {
                return Err(DomainError::NotFound {
                    code: "FILE_NOT_FOUND",
                    message: "요청한 파일을 찾을 수 없습니다.".to_string(),
                });
            };
            if owner_withdrawn_at.is_some() || role != "edit" {
                return Err(DomainError::Forbidden {
                    code: "EDIT_FORBIDDEN",
                    message: "편집 권한이 없는 파일입니다.".to_string(),
                });
            }
        } else if owner_withdrawn_at.is_some() {
            return Err(DomainError::Forbidden {
                code: "EDIT_FORBIDDEN",
                message: "탈퇴한 계정의 파일은 편집할 수 없습니다.".to_string(),
            });
        }

        let parent_id: Option<Uuid> = row.get("parent_id");
        let original_name: String = row.get("name");
        let mime_type: String = row.get("mime_type");
        let is_litpage_doc: bool = row.get("is_litpage_doc");
        let current_revision_id: Uuid = row.get("current_revision_id");
        let shared: bool = row.get("shared");

        // 원본과 충돌 사본 모두 확정과 같은 트랜잭션에서 임시 객체의 회수를 취소한다.
        let claimed = sqlx::query(
            "DELETE FROM drive_revision_cleanup
            WHERE owner_id = $1 AND object_id = $2 AND staged AND due_at > clock_timestamp()",
        )
        .bind(owner_id)
        .bind(cmd.object_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| DomainError::Internal("새 버전 객체 확정 실패".into()))?;
        if claimed.rows_affected() != 1 {
            return Err(DomainError::Internal(
                "새 버전 객체의 저장 기한이 지났습니다.".into(),
            ));
        }
        let object_key = format!("objects/{owner_id}/{}", cmd.object_id);
        if current_revision_id == cmd.expected_revision_id {
            // 정상 저장: 새 리비전 추가 + 최근 10개 / 30일 경과 버전 정리 (DEC-123)
            let next_rev_no: i32 = sqlx::query_scalar(
                "SELECT COALESCE(MAX(revision_no), 0) + 1 FROM file_revisions WHERE file_id = $1",
            )
            .bind(cmd.file_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| DomainError::Internal(format!("다음 버전 번호 계산 실패: {e}")))?;

            let new_rev_id = Uuid::new_v4();
            sqlx::query(
                r#"
                INSERT INTO file_revisions (id, file_id, revision_no, object_key, size_bytes, sha256, created_by, created_at)
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
                "#,
            )
            .bind(new_rev_id)
            .bind(cmd.file_id)
            .bind(next_rev_no)
            .bind(&object_key)
            .bind(cmd.size_bytes)
            .bind(&cmd.sha256)
            .bind(cmd.requester_id)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(|e| DomainError::Internal(format!("새 버전 저장 실패: {e}")))?;

            sqlx::query("UPDATE drive_files SET current_revision_id = $2, thumbnail_status='pending', thumbnail_key=NULL WHERE item_id = $1")
                .bind(cmd.file_id)
                .bind(new_rev_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| DomainError::Internal(format!("현재 버전 갱신 실패: {e}")))?;

            sqlx::query("UPDATE drive_items SET updated_at = $2 WHERE id = $1")
                .bind(cmd.file_id)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(|e| DomainError::Internal(format!("수정 시각 갱신 실패: {e}")))?;

            super::thumbnails::enqueue(&mut tx, cmd.file_id, new_rev_id, &mime_type, now).await?;
            super::thumbnails::enqueue_cleanup(&mut tx, cmd.file_id, current_revision_id, now)
                .await?;

            super::drive_revisions::prune(&mut tx, Some(cmd.file_id), now).await?;

            tx.commit()
                .await
                .map_err(|e| DomainError::Internal(format!("트랜잭션 커밋 실패: {e}")))?;

            Ok(SaveRevisionOutcome::Updated {
                file: DriveItemSummary {
                    document_id: None,
                    id: cmd.file_id,
                    parent_id,
                    kind: DriveItemKind::File,
                    name: original_name,
                    mime_type: Some(mime_type),
                    size_bytes: Some(cmd.size_bytes),
                    is_litpage_doc,
                    thumbnail_status: Some("pending".into()),
                    shared,
                    updated_at: now,
                },
                revision_id: new_rev_id,
                revision_no: next_rev_no,
            })
        } else {
            // 동시 편집 충돌 사본 생성 (DEC-124):
            // - 원본 폴더(parent_id)에 `이름 (충돌 사본)` 새 파일 생성
            // - 소유권은 원본 소유자(owner_id)
            // - 충돌 편집자가 소유자가 아니면 해당 편집자에게 편집 공유 권한 자동 부여
            let siblings = Self::fetch_active_sibling_names(&mut tx, owner_id, parent_id).await?;
            let copy_name = resolve_conflict_copy_name(&siblings, &original_name);

            let copy_item_id = Uuid::new_v4();
            let copy_rev_id = Uuid::new_v4();

            sqlx::query(
                r#"
                INSERT INTO drive_items (id, owner_id, parent_id, kind, name, trashed_at, original_parent_id, created_at, updated_at)
                VALUES ($1, $2, $3, 'file', $4, NULL, NULL, $5, $5)
                "#,
            )
            .bind(copy_item_id)
            .bind(owner_id)
            .bind(parent_id)
            .bind(&copy_name)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(|e| DomainError::Internal(format!("충돌 사본 항목 생성 실패: {e}")))?;

            sqlx::query(
                r#"
                INSERT INTO drive_files (item_id, current_revision_id, mime_type, is_litpage_doc, thumbnail_status, thumbnail_key)
                VALUES ($1, NULL, $2, $3, 'pending', NULL)
                "#,
            )
            .bind(copy_item_id)
            .bind(&mime_type)
            .bind(is_litpage_doc)
            .execute(&mut *tx)
            .await
            .map_err(|e| DomainError::Internal(format!("충돌 사본 파일 메타 생성 실패: {e}")))?;

            sqlx::query(
                r#"
                INSERT INTO file_revisions (id, file_id, revision_no, object_key, size_bytes, sha256, created_by, created_at)
                VALUES ($1, $2, 1, $3, $4, $5, $6, $7)
                "#,
            )
            .bind(copy_rev_id)
            .bind(copy_item_id)
            .bind(&object_key)
            .bind(cmd.size_bytes)
            .bind(&cmd.sha256)
            .bind(cmd.requester_id)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(|e| DomainError::Internal(format!("충돌 사본 리비전 생성 실패: {e}")))?;

            sqlx::query("UPDATE drive_files SET current_revision_id = $2 WHERE item_id = $1")
                .bind(copy_item_id)
                .bind(copy_rev_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| DomainError::Internal(format!("충돌 사본 리비전 연결 실패: {e}")))?;

            let copy_shared = if cmd.requester_id != owner_id {
                sqlx::query(
                    r#"
                    INSERT INTO member_file_shares (file_id, grantee_member_id, role, download_allowed, created_at, updated_at)
                    VALUES ($1, $2, 'edit', TRUE, $3, $3)
                    ON CONFLICT (file_id, grantee_member_id) DO NOTHING
                    "#,
                )
                .bind(copy_item_id)
                .bind(cmd.requester_id)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(|e| DomainError::Internal(format!("충돌 사본 편집자 공유 부여 실패: {e}")))?;
                true
            } else {
                false
            };

            super::thumbnails::enqueue(&mut tx, copy_item_id, copy_rev_id, &mime_type, now).await?;

            tx.commit()
                .await
                .map_err(|e| DomainError::Internal(format!("트랜잭션 커밋 실패: {e}")))?;

            Ok(SaveRevisionOutcome::ConflictCopyCreated {
                conflict_copy: DriveItemSummary {
                    document_id: None,
                    id: copy_item_id,
                    parent_id,
                    kind: DriveItemKind::File,
                    name: copy_name,
                    mime_type: Some(mime_type),
                    size_bytes: Some(cmd.size_bytes),
                    is_litpage_doc,
                    thumbnail_status: Some("pending".to_string()),
                    shared: copy_shared,
                    updated_at: now,
                },
                revision_id: copy_rev_id,
                revision_no: 1,
            })
        }
    }

    async fn get_member_view_descriptor(
        &self,
        requester_id: Uuid,
        file_id: Uuid,
        now: DateTime<Utc>,
    ) -> Result<(PublicLinkAccessInfo, Option<String>), DomainError> {
        let row = sqlx::query(
            r#"
            SELECT
                di.id AS file_id,
                di.owner_id,
                di.name,
                di.updated_at,
                df.mime_type, df.current_revision_id,
                CASE WHEN df.thumbnail_status='ready' AND NOT df.is_litpage_doc
                    THEN df.thumbnail_key END AS thumbnail_key,
                fr.size_bytes,
                fr.object_key,
                owner.withdrawn_at AS owner_withdrawn_at,
                mfs.role AS share_role,
                mfs.download_allowed AS share_download_allowed
            FROM drive_items di
            JOIN drive_files df ON df.item_id = di.id
            JOIN file_revisions fr ON fr.id = df.current_revision_id
            JOIN members owner ON owner.id = di.owner_id
            LEFT JOIN member_file_shares mfs
                ON mfs.file_id = di.id AND mfs.grantee_member_id = $2
            WHERE di.id = $1 AND di.kind = 'file'
                AND NOT EXISTS (SELECT 1 FROM docs_documents d WHERE d.file_id=di.id)
            "#,
        )
        .bind(file_id)
        .bind(requester_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| DomainError::Internal(format!("화면용 파일 정보 조회 실패: {e}")))?;

        let Some(row) = row else {
            return Err(DomainError::NotFound {
                code: "FILE_NOT_FOUND",
                message: "요청한 파일을 찾을 수 없습니다.".to_string(),
            });
        };

        if !self.is_item_active_chain(file_id).await? {
            return Err(DomainError::NotFound {
                code: "FILE_NOT_FOUND",
                message: "요청한 파일을 찾을 수 없습니다.".to_string(),
            });
        }

        let owner_id: Uuid = row.get("owner_id");
        let owner_withdrawn_at: Option<DateTime<Utc>> = row.get("owner_withdrawn_at");

        if let Some(w_at) = owner_withdrawn_at
            && is_retention_expired(w_at, now)
        {
            return Err(DomainError::NotFound {
                code: "FILE_NOT_FOUND",
                message: "요청한 파일을 찾을 수 없습니다.".to_string(),
            });
        }

        let download_allowed = if owner_id == requester_id {
            if owner_withdrawn_at.is_some() {
                return Err(DomainError::NotFound {
                    code: "FILE_NOT_FOUND",
                    message: "요청한 파일을 찾을 수 없습니다.".to_string(),
                });
            }
            true
        } else {
            let share_role: Option<String> = row.get("share_role");
            let Some(role) = share_role else {
                return Err(DomainError::NotFound {
                    code: "FILE_NOT_FOUND",
                    message: "요청한 파일을 찾을 수 없습니다.".to_string(),
                });
            };
            let stored_dl: bool = row
                .get::<Option<bool>, _>("share_download_allowed")
                .unwrap_or(false);
            owner_withdrawn_at.is_none() && (role == "edit" || stored_dl)
        };

        let thumbnail = row
            .get::<Option<String>, _>("thumbnail_key")
            .filter(|key| *key == super::thumbnails::key(file_id, row.get("current_revision_id")));
        Ok((
            PublicLinkAccessInfo {
                file_id: row.get("file_id"),
                name: row.get("name"),
                mime_type: row.get("mime_type"),
                size_bytes: row.get("size_bytes"),
                object_key: row.get("object_key"),
                download_allowed,
                updated_at: row.get("updated_at"),
            },
            thumbnail,
        ))
    }

    async fn get_public_link_row(
        &self,
        owner_id: Uuid,
        file_id: Uuid,
    ) -> Result<Option<RawPublicLinkRow>, DomainError> {
        self.verify_owned_active_file(owner_id, file_id).await?;

        let row = sqlx::query(
            r#"
            SELECT file_id, enabled, download_allowed, link_key_sealed, updated_at
            FROM public_file_links
            WHERE file_id = $1
            "#,
        )
        .bind(file_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| DomainError::Internal(format!("공개 링크 조회 실패: {e}")))?;

        Ok(row.map(|r| RawPublicLinkRow {
            file_id: r.get("file_id"),
            enabled: r.get("enabled"),
            download_allowed: r.get("download_allowed"),
            link_key_sealed: r.get("link_key_sealed"),
            updated_at: r.get("updated_at"),
        }))
    }

    async fn upsert_public_link(
        &self,
        owner_id: Uuid,
        file_id: Uuid,
        enabled: bool,
        download_allowed: bool,
        new_digest: &[u8; 32],
        new_sealed: &[u8],
        now: DateTime<Utc>,
    ) -> Result<RawPublicLinkRow, DomainError> {
        self.verify_owned_active_file(owner_id, file_id).await?;

        if enabled
            && sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM docs_documents WHERE file_id=$1)",
            )
            .bind(file_id)
            .fetch_one(&self.pool)
            .await
            .map_err(|_| DomainError::Internal("문서 확인 실패".into()))?
        {
            return Err(DomainError::Forbidden {
                code: "DOCUMENT_LINK_UNAVAILABLE",
                message: "나루닥스에서는 문서 안의 공개 읽기 링크를 이용해 주세요.".into(),
            });
        }
        let row = sqlx::query(
            r#"
            INSERT INTO public_file_links (file_id, link_key_digest, link_key_sealed, enabled, download_allowed, created_at, updated_at)
            VALUES ($1, $2, $3, $4, $5, $6, $6)
            ON CONFLICT (file_id)
            DO UPDATE SET
                enabled = EXCLUDED.enabled,
                download_allowed = EXCLUDED.download_allowed,
                updated_at = EXCLUDED.updated_at
            RETURNING file_id, enabled, download_allowed, link_key_sealed, updated_at
            "#,
        )
        .bind(file_id)
        .bind(&new_digest[..])
        .bind(new_sealed)
        .bind(enabled)
        .bind(download_allowed)
        .bind(now)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| DomainError::Internal(format!("공개 링크 저장 실패: {e}")))?;

        Ok(RawPublicLinkRow {
            file_id: row.get("file_id"),
            enabled: row.get("enabled"),
            download_allowed: row.get("download_allowed"),
            link_key_sealed: row.get("link_key_sealed"),
            updated_at: row.get("updated_at"),
        })
    }

    async fn delete_public_link(&self, owner_id: Uuid, file_id: Uuid) -> Result<(), DomainError> {
        self.verify_owned_active_file(owner_id, file_id).await?;

        let res = sqlx::query("DELETE FROM public_file_links WHERE file_id = $1")
            .bind(file_id)
            .execute(&self.pool)
            .await
            .map_err(|e| DomainError::Internal(format!("공개 링크 삭제 실패: {e}")))?;

        if res.rows_affected() == 0 {
            return Err(DomainError::NotFound {
                code: "PUBLIC_LINK_NOT_FOUND",
                message: "삭제할 공개 링크가 존재하지 않습니다.".to_string(),
            });
        }
        Ok(())
    }

    async fn resolve_public_link(
        &self,
        link_key_digest: &[u8; 32],
        now: DateTime<Utc>,
    ) -> Result<PublicLinkAccessInfo, DomainError> {
        let row = sqlx::query(
            r#"
            SELECT
                di.id AS file_id,
                di.name,
                di.updated_at,
                df.mime_type,
                fr.size_bytes,
                fr.object_key,
                pfl.enabled,
                pfl.download_allowed,
                owner.withdrawn_at AS owner_withdrawn_at
            FROM public_file_links pfl
            JOIN drive_items di ON di.id = pfl.file_id
            JOIN drive_files df ON df.item_id = di.id
            JOIN file_revisions fr ON fr.id = df.current_revision_id
            JOIN members owner ON owner.id = di.owner_id
            WHERE pfl.link_key_digest = $1 AND di.kind = 'file'
                AND NOT EXISTS (SELECT 1 FROM docs_documents d WHERE d.file_id=di.id)
            "#,
        )
        .bind(&link_key_digest[..])
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| DomainError::Internal(format!("공개 링크 해석 실패: {e}")))?;

        // 꺼짐·존재하지 않음·휴지통·탈퇴 만료 모두 사유 무관 단일 안내 반환 (FR-DRV-007)
        let Some(row) = row else {
            return Err(public_link_unavailable());
        };

        let enabled: bool = row.get("enabled");
        if !enabled {
            return Err(public_link_unavailable());
        }

        let file_id: Uuid = row.get("file_id");
        if !self.is_item_active_chain(file_id).await? {
            return Err(public_link_unavailable());
        }

        let owner_withdrawn_at: Option<DateTime<Utc>> = row.get("owner_withdrawn_at");
        if let Some(w_at) = owner_withdrawn_at
            && is_retention_expired(w_at, now)
        {
            return Err(public_link_unavailable());
        }

        // 소유자 탈퇴 보관 중에는 보기만 가능, 다운로드 강제 차단 (DEC-111)
        let stored_download: bool = row.get("download_allowed");
        let download_allowed = stored_download && owner_withdrawn_at.is_none();

        Ok(PublicLinkAccessInfo {
            file_id,
            name: row.get("name"),
            mime_type: row.get("mime_type"),
            size_bytes: row.get("size_bytes"),
            object_key: row.get("object_key"),
            download_allowed,
            updated_at: row.get("updated_at"),
        })
    }
}
