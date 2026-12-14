//! 잡 행만 선점해 변환하고, 결과를 반영할 때에만 파일을 잠근다.
use chrono::{DateTime, Utc};
use naru_core::{application::ports::ObjectStore, domain::error::DomainError};
use serde::Deserialize;
use sqlx::{PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

use super::sharing_repo::PgSharingRepository;
use crate::storage::{local::LocalObjectStore, preview};

fn failed(_: sqlx::Error) -> DomainError {
    DomainError::Internal("썸네일 작업 처리 실패".into())
}

pub(super) fn key(file: Uuid, revision: Uuid) -> String {
    format!("thumbnails/{file}/{revision}.webp")
}

pub(super) async fn enqueue(
    tx: &mut Transaction<'_, Postgres>,
    file: Uuid,
    revision: Uuid,
    mime: &str,
    now: DateTime<Utc>,
) -> Result<(), DomainError> {
    let payload = serde_json::json!({"fileId": file, "revisionId": revision, "mimeType": mime});
    sqlx::query(
        "INSERT INTO background_jobs(id,job_type,payload,run_after,created_at,updated_at)
                 VALUES($1,'generate_thumbnail',$2,$3,$3,$3)",
    )
    .bind(Uuid::new_v4())
    .bind(payload)
    .bind(now)
    .execute(&mut **tx)
    .await
    .map_err(failed)?;
    Ok(())
}

// 디스크에 기록한 직후 트랜잭션이 취소된 경우까지 정리하도록 이전 키 유무에 의존하지 않는다.
pub(super) async fn enqueue_cleanup(
    tx: &mut Transaction<'_, Postgres>,
    file: Uuid,
    revision: Uuid,
    now: DateTime<Utc>,
) -> Result<(), DomainError> {
    sqlx::query(
        "INSERT INTO background_jobs(id,job_type,payload,run_after,created_at,updated_at)
         VALUES($1,'delete_thumbnail',$2,$3,$3,$3)",
    )
    .bind(Uuid::new_v4())
    .bind(serde_json::json!({"fileId":file,"revisionId":revision}))
    .bind(now)
    .execute(&mut **tx)
    .await
    .map_err(failed)?;
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Target {
    file_id: Uuid,
    revision_id: Uuid,
}

enum Outcome {
    Done,
    Trashed,
    Retry,
    Failed,
}

/// 작업 도중 워커가 종료되면 트랜잭션과 함께 선점도 해제된다.
pub async fn tick(pool: &PgPool, store: &LocalObjectStore) -> Result<bool, DomainError> {
    let mut tx = pool.begin().await.map_err(failed)?;
    let job = sqlx::query(
        "SELECT id, job_type, payload, attempts FROM background_jobs
         WHERE job_type IN ('generate_thumbnail','delete_thumbnail') AND status='pending' AND run_after <= now()
         ORDER BY run_after, id LIMIT 1 FOR UPDATE SKIP LOCKED",
    )
    .fetch_optional(&mut *tx)
    .await
    .map_err(failed)?;
    let Some(job) = job else {
        return Ok(false);
    };
    let attempt = job.get::<i32, _>("attempts") + 1;
    let outcome = match serde_json::from_value::<Target>(job.get("payload")) {
        Ok(target) if job.get::<&str, _>("job_type") == "delete_thumbnail" => {
            let current = sqlx::query_scalar::<_, Option<Uuid>>(
                "SELECT current_revision_id FROM drive_files WHERE item_id=$1 FOR SHARE",
            )
            .bind(target.file_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(failed)?
            .flatten();
            if current == Some(target.revision_id)
                || store
                    .delete_if_exists(&key(target.file_id, target.revision_id))
                    .await
                    .is_ok()
            {
                Outcome::Done
            } else {
                Outcome::Retry
            }
        }
        Ok(target) => generate(&mut tx, store, target, attempt).await?,
        Err(_) => Outcome::Failed,
    };
    let (status, delay, error) = match outcome {
        Outcome::Done => ("done", 0, None),
        Outcome::Trashed => ("pending", 300, None),
        Outcome::Retry => (
            "pending",
            10 * attempt.min(30),
            Some("THUMBNAIL_UNAVAILABLE"),
        ),
        Outcome::Failed => ("failed", 0, Some("THUMBNAIL_UNAVAILABLE")),
    };
    sqlx::query(
        "UPDATE background_jobs SET status=$2, attempts=$3, last_error=$4,
                 run_after=clock_timestamp()+make_interval(secs=>$5), updated_at=clock_timestamp() WHERE id=$1",
    )
    .bind(job.get::<Uuid, _>("id"))
    .bind(status)
    .bind(if matches!(outcome, Outcome::Trashed) {
        attempt - 1
    } else {
        attempt
    })
    .bind(error)
    .bind(f64::from(delay))
    .execute(&mut *tx)
    .await
    .map_err(failed)?;
    tx.commit().await.map_err(failed)?;
    Ok(true)
}

async fn generate(
    tx: &mut Transaction<'_, Postgres>,
    store: &LocalObjectStore,
    target: Target,
    attempt: i32,
) -> Result<Outcome, DomainError> {
    let Target {
        file_id,
        revision_id,
    } = target;
    let source = sqlx::query(
        "SELECT f.mime_type, f.is_litpage_doc, r.object_key, r.size_bytes, r.sha256
         FROM drive_files f JOIN file_revisions r ON r.id=f.current_revision_id AND r.file_id=f.item_id
         WHERE f.item_id=$1 AND r.id=$2 AND f.thumbnail_status='pending'
         AND NOT EXISTS (SELECT 1 FROM docs_documents WHERE file_id=$1)"
    ).bind(file_id).bind(revision_id).fetch_optional(&mut **tx).await.map_err(failed)?;
    let Some(source) = source else {
        return Ok(Outcome::Done);
    };
    if !PgSharingRepository::is_item_active_chain_tx(tx, file_id).await? {
        return Ok(Outcome::Trashed);
    }
    let result = if source.get::<bool, _>("is_litpage_doc") {
        Ok(None)
    } else {
        preview::thumbnail(
            store,
            source.get("object_key"),
            source.get("mime_type"),
            source.get("size_bytes"),
            source.get("sha256"),
        )
        .await
    };
    // 저장·삭제·중복 잡이 먼저 확정되면 변환본을 쓰지 않는다.
    let current = sqlx::query(
        "SELECT i.id FROM drive_items i JOIN drive_files f ON i.id=f.item_id
         WHERE i.id=$1 AND f.current_revision_id=$2 AND f.thumbnail_status='pending'
         FOR UPDATE OF i,f",
    )
    .bind(file_id)
    .bind(revision_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(failed)?;
    if current.is_none() {
        return Ok(Outcome::Done);
    }
    if !PgSharingRepository::is_item_active_chain_tx(tx, file_id).await? {
        return Ok(Outcome::Trashed);
    }
    let saved = match result {
        Ok(Some(bytes)) => {
            let key = key(file_id, revision_id);
            store.put_bytes(&key, bytes.into()).await.map(|_| Some(key))
        }
        Ok(None) => Ok(None),
        Err(err) => Err(err),
    };
    let (status, key, outcome) = match saved {
        Ok(Some(key)) => ("ready", Some(key), Outcome::Done),
        Ok(None) => ("unsupported", None, Outcome::Done),
        Err(_) if attempt < 3 => return Ok(Outcome::Retry),
        Err(_) => ("failed", None, Outcome::Failed),
    };
    sqlx::query("UPDATE drive_files SET thumbnail_status=$2,thumbnail_key=$3 WHERE item_id=$1")
        .bind(file_id)
        .bind(status)
        .bind(key)
        .execute(&mut **tx)
        .await
        .map_err(failed)?;
    Ok(outcome)
}
