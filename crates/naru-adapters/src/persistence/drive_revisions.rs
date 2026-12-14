//! 일반 파일의 이전 버전과 확정되지 않은 저장 객체를 회수한다.
use chrono::{DateTime, Duration, Utc};
use naru_core::domain::error::DomainError;
use naru_core::domain::sharing::{FILE_REVISION_RETENTION_DAYS, MAX_FILE_REVISIONS};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::storage::local::LocalObjectStore;

const BATCH: i64 = 64;

fn failed(_: sqlx::Error) -> DomainError {
    DomainError::Internal("일반 파일 버전 정리 실패".into())
}

/// 저장은 잠근 파일의 개수와 기간을 함께 적용한다. 워커는 저장이 없는 파일의 기간만 적용한다.
pub(super) async fn prune(
    tx: &mut Transaction<'_, Postgres>,
    file_id: Option<Uuid>,
    now: DateTime<Utc>,
) -> Result<(), DomainError> {
    sqlx::query(
        r#"
        WITH stale AS (
            SELECT r.id, i.owner_id
            FROM file_revisions r
            JOIN drive_files f ON f.item_id = r.file_id
            JOIN drive_items i ON i.id = f.item_id
            WHERE ($1::uuid IS NULL OR r.file_id = $1)
              AND (r.created_at < $2 OR ($1 IS NOT NULL AND r.id IN (
                  SELECT id FROM file_revisions WHERE file_id = $1
                  ORDER BY revision_no DESC OFFSET $3
              )))
              AND r.id <> f.current_revision_id
              AND NOT EXISTS (SELECT 1 FROM drive_files WHERE current_revision_id = r.id)
              AND NOT f.is_litpage_doc
              AND NOT EXISTS (SELECT 1 FROM docs_documents WHERE file_id = r.file_id)
              AND NOT EXISTS (SELECT 1 FROM docs_packages WHERE revision_id = r.id)
              AND r.object_key ~ ('^objects/' || i.owner_id::text ||
                  '/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$')
            ORDER BY r.created_at, r.id
            LIMIT $4
            FOR UPDATE OF f SKIP LOCKED
        ), removed AS (
            DELETE FROM file_revisions r USING stale
            WHERE r.id = stale.id
            RETURNING stale.owner_id, split_part(r.object_key, '/', 3)::uuid AS object_id
        )
        INSERT INTO drive_revision_cleanup(owner_id, object_id)
        SELECT owner_id, object_id FROM removed
        ON CONFLICT DO NOTHING
        "#,
    )
    .bind(file_id)
    .bind(now - Duration::days(FILE_REVISION_RETENTION_DAYS))
    .bind(MAX_FILE_REVISIONS as i64)
    .bind(file_id.is_none().then_some(BATCH))
    .execute(&mut **tx)
    .await
    .map_err(failed)?;
    Ok(())
}

async fn cleanup_one(pool: &PgPool, store: &LocalObjectStore) -> Result<bool, DomainError> {
    let mut tx = pool.begin().await.map_err(failed)?;
    let next = sqlx::query_as::<_, (Uuid, Uuid)>(
        "SELECT owner_id, object_id FROM drive_revision_cleanup
         WHERE due_at <= now() ORDER BY due_at, owner_id, object_id
         LIMIT 1 FOR UPDATE SKIP LOCKED",
    )
    .fetch_optional(&mut *tx)
    .await
    .map_err(failed)?;
    let Some((owner, object)) = next else {
        tx.commit().await.map_err(failed)?;
        return Ok(false);
    };

    // 저장 시 발급한 UUID는 재사용하지 않는다. 대기열 잠금은 확정·다른 워커와 공유한다.
    let referenced = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM file_revisions WHERE object_key = $1)
             OR EXISTS(SELECT 1 FROM docs_attachments WHERE object_key = $1)
             OR EXISTS(SELECT 1 FROM drive_files WHERE thumbnail_key = $1)",
    )
    .bind(format!("objects/{owner}/{object}"))
    .fetch_one(&mut *tx)
    .await
    .map_err(failed)?;

    let statement = if referenced || store.delete_revision_object(owner, object).await.is_err() {
        if !referenced {
            tracing::warn!("일반 파일 버전 객체 삭제를 다음 주기에 재시도합니다.");
        }
        "UPDATE drive_revision_cleanup SET staged = FALSE, due_at = now() + interval '1 minute'
         WHERE owner_id = $1 AND object_id = $2"
    } else {
        "DELETE FROM drive_revision_cleanup WHERE owner_id = $1 AND object_id = $2"
    };
    sqlx::query(statement)
        .bind(owner)
        .bind(object)
        .execute(&mut *tx)
        .await
        .map_err(failed)?;
    tx.commit().await.map_err(failed)?;
    Ok(true)
}

pub async fn tick(pool: &PgPool, store: &LocalObjectStore) -> Result<(), DomainError> {
    let mut tx = pool.begin().await.map_err(failed)?;
    prune(&mut tx, None, Utc::now()).await?;
    tx.commit().await.map_err(failed)?;

    // 행 정리가 커밋된 뒤에만 삭제한다. 중간 종료 시 이미 없는 객체도 성공으로 처리한다.
    for _ in 0..BATCH {
        if !cleanup_one(pool, store).await? {
            break;
        }
    }
    Ok(())
}
