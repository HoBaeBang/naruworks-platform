use std::sync::Arc;

use async_trait::async_trait;
use naru_core::application::docs::{
    DocsRepository, DocumentAccess, DocumentHead, DocumentSnapshot, Paragraph, ReplaceParagraph,
};
use naru_core::application::ports::Clock;
use naru_core::domain::error::DomainError;
use naru_core::domain::session::is_session_expired;
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

use super::sharing_repo::PgSharingRepository;

pub struct PgDocsRepository {
    pool: PgPool,
    clock: Arc<dyn Clock>,
}

fn db_error(_: sqlx::Error) -> DomainError {
    DomainError::Internal("나루닥스 저장소 처리 실패".into())
}

fn unavailable() -> DomainError {
    DomainError::NotFound {
        code: "DOCUMENT_UNAVAILABLE",
        message: "열 수 없는 문서입니다.".into(),
    }
}

impl PgDocsRepository {
    pub fn new(pool: PgPool, clock: Arc<dyn Clock>) -> Self {
        Self { pool, clock }
    }

    // 세션 갱신 시에도 유지되는 기기별 세션 ID를 검사한다. 구독은 활동 시각을 연장하지 않는다.
    async fn authorize(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        access: DocumentAccess,
        write: bool,
    ) -> Result<(Uuid, DocumentHead), DomainError> {
        let lock = if write {
            "FOR UPDATE OF d"
        } else {
            "FOR SHARE OF d"
        };
        let row = sqlx::query(&format!(
            "SELECT d.file_id, d.head_seq, i.owner_id, s.login_started_at, s.last_activity_at
             FROM docs_documents d
             JOIN drive_items i ON i.id = d.file_id
             JOIN members owner ON owner.id = i.owner_id
             JOIN sessions s ON s.id = $2 AND s.member_id = $3
             JOIN members m ON m.id = s.member_id
             JOIN services svc ON svc.slug = 'naru-docs' AND svc.kind = 'native'
             WHERE d.id = $1 AND d.schema_version = 1 AND svc.visible
                AND m.withdrawn_at IS NULL AND NOT m.suspended AND owner.withdrawn_at IS NULL
                AND i.trashed_at IS NULL AND i.kind = 'file'
             {lock} FOR SHARE OF s, m, owner, svc, i"
        ))
        .bind(access.document_id)
        .bind(access.session_id)
        .bind(access.member_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_error)?
        .ok_or_else(unavailable)?;
        let file_id: Uuid = row.get("file_id");
        if is_session_expired(
            row.get("login_started_at"),
            row.get("last_activity_at"),
            self.clock.now(),
        ) || !PgSharingRepository::is_item_active_chain_tx(tx, file_id).await?
        {
            return Err(unavailable());
        }
        let can_edit = if row.get::<Uuid, _>("owner_id") == access.member_id {
            true
        } else {
            // 보기 전용이며 다운로드가 금지된 회원에게는 원문을 보내지 않는다.
            sqlx::query_scalar::<_,bool>(
                "SELECT role = 'edit' FROM member_file_shares
                 WHERE file_id = $1 AND grantee_member_id = $2 AND (role = 'edit' OR download_allowed)
                 FOR SHARE"
            ).bind(file_id).bind(access.member_id).fetch_optional(&mut **tx).await.map_err(db_error)?
                .ok_or_else(unavailable)?
        };
        if write && !can_edit {
            return Err(DomainError::Forbidden {
                code: "EDIT_FORBIDDEN",
                message: "편집 권한이 필요합니다.".into(),
            });
        }
        Ok((
            file_id,
            DocumentHead {
                head_seq: row.get("head_seq"),
                can_edit,
            },
        ))
    }
}

#[async_trait]
impl DocsRepository for PgDocsRepository {
    async fn head(&self, access: DocumentAccess) -> Result<DocumentHead, DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let (_, head) = self.authorize(&mut tx, access, false).await?;
        tx.commit().await.map_err(db_error)?;
        Ok(head)
    }

    async fn snapshot(&self, access: DocumentAccess) -> Result<DocumentSnapshot, DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let (file_id, head) = self.authorize(&mut tx, access, false).await?;
        let blocks = sqlx::query(
            "SELECT id, body, last_seq FROM docs_blocks WHERE document_id = $1 ORDER BY position",
        )
        .bind(access.document_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|r| Paragraph {
            id: r.get("id"),
            text: r.get("body"),
            last_seq: r.get("last_seq"),
        })
        .collect();
        tx.commit().await.map_err(db_error)?;
        Ok(DocumentSnapshot {
            head,
            file_id,
            blocks,
        })
    }

    async fn apply(
        &self,
        access: DocumentAccess,
        change: ReplaceParagraph,
    ) -> Result<i64, DomainError> {
        change.validate()?;
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let (_, head) = self.authorize(&mut tx, access, true).await?;
        let id = access.document_id;
        let digest = Sha256::digest(change.text.as_bytes()).to_vec();
        if let Some(row) = sqlx::query(
            "SELECT seq, block_id, base_seq, body_sha256 FROM docs_changes
             WHERE document_id = $1 AND actor_id = $2 AND change_id = $3",
        )
        .bind(id)
        .bind(access.member_id)
        .bind(change.change_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?
        {
            if row.get::<Uuid, _>("block_id") != change.block_id
                || row.get::<i64, _>("base_seq") != change.base_seq
                || row.get::<Vec<u8>, _>("body_sha256") != digest
            {
                return Err(DomainError::Conflict {
                    code: "CHANGE_ID_REUSED",
                    message: "이미 다른 요청에 사용한 변경 ID입니다.".into(),
                });
            }
            tx.commit().await.map_err(db_error)?;
            return Ok(row.get("seq"));
        }
        let last_seq = sqlx::query_scalar(
            "SELECT last_seq FROM docs_blocks WHERE document_id = $1 AND id = $2",
        )
        .bind(id)
        .bind(change.block_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?
        .ok_or_else(unavailable)?;
        change.check_version(last_seq, head.head_seq)?;
        let seq: i64 = sqlx::query_scalar(
            "UPDATE docs_documents SET head_seq = head_seq + 1 WHERE id = $1 RETURNING head_seq",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_error)?;
        sqlx::query(
            "UPDATE docs_blocks SET body = $3, last_seq = $4 WHERE document_id = $1 AND id = $2",
        )
        .bind(id)
        .bind(change.block_id)
        .bind(&change.text)
        .bind(seq)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        sqlx::query("INSERT INTO docs_changes (document_id, seq, actor_id, change_id, block_id, base_seq, body, body_sha256)
                     VALUES ($1,$2,$3,$4,$5,$6,$7,$8)")
            .bind(id).bind(seq).bind(access.member_id).bind(change.change_id).bind(change.block_id)
            .bind(change.base_seq).bind(change.text).bind(digest).execute(&mut *tx).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(seq)
    }
}
