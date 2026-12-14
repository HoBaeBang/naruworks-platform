//! DB에서 확정한 소유자와 객체 경로만 다룬다. 저장소 전체를 검색하지 않는다.
use naru_core::{application::ports::ObjectStore, domain::error::DomainError};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

fn failed(_: sqlx::Error) -> DomainError {
    DomainError::Internal("만료된 객체 정리 실패".into())
}

pub(super) async fn queue_files(
    tx: &mut Transaction<'_, Postgres>,
    ids: &[Uuid],
) -> Result<(), DomainError> {
    sqlx::query(
        "INSERT INTO expiry_object_cleanup(object_key)
         SELECT r.object_key FROM file_revisions r JOIN drive_items i ON i.id=r.file_id
         WHERE r.file_id=ANY($1) AND r.object_key LIKE 'objects/' || i.owner_id || '/%'
         UNION
         SELECT thumbnail_key FROM drive_files
         WHERE item_id=ANY($1) AND thumbnail_key LIKE 'thumbnails/' || item_id || '/%.webp'
         ON CONFLICT DO NOTHING",
    )
    .bind(ids)
    .execute(&mut **tx)
    .await
    .map_err(failed)?;
    Ok(())
}

fn canonical(id: &str) -> bool {
    Uuid::parse_str(id).is_ok_and(|n| n.to_string() == id)
}

fn allowed(key: &str, docs: bool) -> bool {
    match (docs, key.split('/').collect::<Vec<_>>().as_slice()) {
        (true, ["docs-packages", doc, "attachments", attachment]) => {
            canonical(doc) && canonical(attachment)
        }
        (true, ["docs-packages", doc, zip]) => {
            canonical(doc) && zip.strip_suffix(".naru-meta.zip").is_some_and(canonical)
        }
        (false, ["objects", owner, id]) => canonical(owner) && canonical(id),
        (false, ["thumbnails", file, image]) => {
            canonical(file) && image.strip_suffix(".webp").is_some_and(canonical)
        }
        (false, [".uploads", upload, part]) => {
            canonical(upload)
                && part.strip_prefix("part-").is_some_and(|s| {
                    s.len() == 5
                        && s.bytes().all(|b| b.is_ascii_digit())
                        && s.parse::<i32>().is_ok_and(|n| (1..=10000).contains(&n))
                })
        }
        _ => false,
    }
}

pub(super) async fn drain(
    pool: &PgPool,
    store: &dyn ObjectStore,
    docs: bool,
) -> Result<(), DomainError> {
    let table = if docs {
        "docs_package_cleanup"
    } else {
        "expiry_object_cleanup"
    };
    let pick=format!("SELECT object_key FROM {table} WHERE due_at<=now()
        AND (retry_at IS NULL OR retry_at<=now()) ORDER BY due_at,object_key LIMIT 1 FOR UPDATE SKIP LOCKED");
    let retry =
        format!("UPDATE {table} SET retry_at=now()+interval '1 minute' WHERE object_key=$1");
    let finish = format!("DELETE FROM {table} WHERE object_key=$1");
    for _ in 0..64 {
        let mut tx = pool.begin().await.map_err(failed)?;
        let next: Option<String> = sqlx::query_scalar(&pick)
            .fetch_optional(&mut *tx)
            .await
            .map_err(failed)?;
        let Some(key) = next else {
            tx.commit().await.map_err(failed)?;
            break;
        };
        // DB 행이 남아 있거나 마운트·경로를 신뢰할 수 없으면 보류한다.
        // due_at은 문서 발행 가능 기한이므로 재시도 시각과 분리한다.
        let referenced: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM file_revisions WHERE object_key=$1)
                 OR EXISTS(SELECT 1 FROM docs_attachments WHERE object_key=$1)
                 OR EXISTS(SELECT 1 FROM drive_files WHERE thumbnail_key=$1)
                 OR EXISTS(SELECT 1 FROM upload_sessions
                           WHERE $1 LIKE '.uploads/%' AND id::text=split_part($1,'/',2))",
        )
        .bind(&key)
        .fetch_one(&mut *tx)
        .await
        .map_err(failed)?;
        let done = cfg!(unix)
            && allowed(&key, docs)
            && !referenced
            && store.delete_if_exists(&key).await.is_ok();
        if !done && !referenced {
            tracing::warn!("저장소 경로나 만료 객체를 확인할 수 없어 회수를 보류합니다.");
        }
        sqlx::query(if done { &finish } else { &retry })
            .bind(&key)
            .execute(&mut *tx)
            .await
            .map_err(failed)?;
        tx.commit().await.map_err(failed)?;
    }
    Ok(())
}
