//! 휴지통 항목과 탈퇴 회원의 달력 30일 만료 처리.
use chrono::{DateTime, Utc};
use naru_core::domain::{
    error::DomainError,
    retention::{expired_before, is_retention_expired},
};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

type Tx<'a> = Transaction<'a, Postgres>;
const BATCH: i64 = 32;

fn failed(_: sqlx::Error) -> DomainError {
    DomainError::Internal("보관 만료 처리 실패".into())
}

fn inconsistent() -> DomainError {
    DomainError::Internal("다른 항목의 참조가 있어 영구 삭제를 보류했습니다.".into())
}

/// 대상과 각 하위 항목을 잠근 뒤 호출한다. 참조하는 부모 행의 잠금은 새 자식 삽입도 막는다.
async fn purge_items(tx: &mut Tx<'_>, ids: &[Uuid], now: DateTime<Utc>) -> Result<(), DomainError> {
    if ids.is_empty() {
        return Ok(());
    }
    sqlx::query("SELECT item_id FROM drive_files WHERE item_id=ANY($1) FOR UPDATE")
        .bind(ids)
        .execute(&mut **tx)
        .await
        .map_err(failed)?;
    sqlx::query("SELECT id FROM file_revisions WHERE file_id=ANY($1) FOR UPDATE")
        .bind(ids)
        .execute(&mut **tx)
        .await
        .map_err(failed)?;

    // parent_id의 CASCADE나 current_revision_id의 SET NULL이 다른 파일에 번지지 않도록 한다.
    let unsafe_link: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM drive_items WHERE parent_id=ANY($1) AND NOT (id=ANY($1)))
          OR EXISTS(SELECT 1 FROM drive_files f JOIN file_revisions r ON r.id=f.current_revision_id
                    WHERE r.file_id=ANY($1) AND NOT (f.item_id=ANY($1)))",
    )
    .bind(ids)
    .fetch_one(&mut **tx)
    .await
    .map_err(failed)?;
    if unsafe_link {
        return Err(inconsistent());
    }

    super::expiry_objects::queue_files(tx, ids).await?;
    sqlx::query("DELETE FROM litpage_storage_folders WHERE folder_item_id=ANY($1)")
        .bind(ids)
        .execute(&mut **tx)
        .await
        .map_err(failed)?;
    sqlx::query(
        "DELETE FROM background_jobs WHERE job_type='generate_thumbnail'
                 AND payload->>'fileId' IN (SELECT id::text FROM unnest($1::uuid[]) AS id)",
    )
    .bind(ids)
    .execute(&mut **tx)
    .await
    .map_err(failed)?;
    sqlx::query(
        "INSERT INTO deletion_events(target_id,kind,occurred_at)
                 SELECT id,'drive_item_purged',$2 FROM unnest($1::uuid[]) AS id",
    )
    .bind(ids)
    .bind(now)
    .execute(&mut **tx)
    .await
    .map_err(failed)?;
    sqlx::query("DELETE FROM drive_items WHERE id=ANY($1)")
        .bind(ids)
        .execute(&mut **tx)
        .await
        .map_err(failed)?;
    Ok(())
}

async fn purge_trash(tx: &mut Tx<'_>, root: Uuid, now: DateTime<Utc>) -> Result<(), DomainError> {
    let entry: Option<(Uuid, DateTime<Utc>)> = sqlx::query_as(
        "SELECT owner_id,trashed_at FROM drive_items WHERE id=$1 AND trashed_at IS NOT NULL
         FOR UPDATE SKIP LOCKED",
    )
    .bind(root)
    .fetch_optional(&mut **tx)
    .await
    .map_err(failed)?;
    let Some((owner, started)) = entry else {
        return Ok(());
    };
    if !is_retention_expired(started, now) {
        return Ok(());
    }

    // 잠근 부모에서 한 단계씩 내려간다. 복원이 먼저 끝난 자식은 새 위치를 따른다.
    let mut ids = vec![root];
    let mut offset = 0;
    while offset < ids.len() {
        let children: Vec<(Uuid, Uuid, Option<DateTime<Utc>>)> = sqlx::query_as(
            "SELECT id,owner_id,trashed_at FROM drive_items WHERE parent_id=ANY($1)
             ORDER BY id FOR UPDATE",
        )
        .bind(&ids[offset..])
        .fetch_all(&mut **tx)
        .await
        .map_err(failed)?;
        offset = ids.len();
        let mut keep = Vec::new();
        for (id, child_owner, trashed) in children {
            if child_owner != owner || id == root {
                return Err(inconsistent());
            }
            if trashed.is_some_and(|date| !is_retention_expired(date, now)) {
                keep.push(id);
            } else {
                ids.push(id);
            }
        }
        if !keep.is_empty() {
            sqlx::query(
                "UPDATE drive_items SET parent_id=NULL, original_parent_id=NULL WHERE id=ANY($1)",
            )
            .bind(keep)
            .execute(&mut **tx)
            .await
            .map_err(failed)?;
        }
    }
    purge_items(tx, &ids, now).await
}

/// 워커와 재가입 모두 만료를 재확인하고 회원을 잠근 상태에서 호출한다.
pub(super) async fn purge_member(
    tx: &mut Tx<'_>,
    member: Uuid,
    now: DateTime<Utc>,
) -> Result<(), DomainError> {
    let ids: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM drive_items WHERE owner_id=$1 ORDER BY id FOR UPDATE")
            .bind(member)
            .fetch_all(&mut **tx)
            .await
            .map_err(failed)?;
    purge_items(tx, &ids, now).await?;
    sqlx::query("SELECT id FROM upload_sessions WHERE owner_id=$1 FOR UPDATE")
        .bind(member)
        .execute(&mut **tx)
        .await
        .map_err(failed)?;
    sqlx::query(
        "INSERT INTO expiry_object_cleanup(object_key)
        SELECT '.uploads/' || u.id || '/part-' || lpad(p.part_number::text,5,'0')
        FROM upload_sessions u JOIN upload_parts p ON p.upload_id=u.id
        WHERE u.owner_id=$1 ON CONFLICT DO NOTHING",
    )
    .bind(member)
    .execute(&mut **tx)
    .await
    .map_err(failed)?;

    sqlx::query(
        "INSERT INTO deletion_events(target_id,kind,occurred_at) VALUES($1,'member_purged',$2)",
    )
    .bind(member)
    .bind(now)
    .execute(&mut **tx)
    .await
    .map_err(failed)?;
    let removed = sqlx::query(
        "DELETE FROM members WHERE id=$1 AND NOT EXISTS
                            (SELECT 1 FROM admin_audit_logs WHERE actor_id=$1)",
    )
    .bind(member)
    .execute(&mut **tx)
    .await
    .map_err(failed)?;
    if removed.rows_affected() == 0 {
        // 감사 기록의 actor_id는 삭제 제한 FK다. 회원 UUID 외의 식별 정보와 개인 데이터를 지운다.
        for query in [
            "DELETE FROM member_settings WHERE member_id=$1",
            "DELETE FROM sessions WHERE member_id=$1",
            "DELETE FROM member_file_shares WHERE grantee_member_id=$1",
            "DELETE FROM upload_sessions WHERE owner_id=$1",
            "DELETE FROM docs_storage_folders WHERE member_id=$1",
            "DELETE FROM litpage_storage_folders WHERE member_id=$1",
            "UPDATE file_revisions SET created_by=NULL WHERE created_by=$1",
        ] {
            sqlx::query(query)
                .bind(member)
                .execute(&mut **tx)
                .await
                .map_err(failed)?;
        }
        sqlx::query(
            "UPDATE members SET google_subject='purged:' || id, google_name='',
             google_email='purged',photo_url=NULL,suspended=FALSE,withdrawn_at=$2,
             created_at=$2,updated_at=$2,purged_at=$2 WHERE id=$1",
        )
        .bind(member)
        .bind(now)
        .execute(&mut **tx)
        .await
        .map_err(failed)?;
    }
    Ok(())
}

async fn process(
    pool: &PgPool,
    id: Uuid,
    member: bool,
    now: DateTime<Utc>,
) -> Result<(), DomainError> {
    let mut tx = pool.begin().await.map_err(failed)?;
    if member {
        let started: Option<DateTime<Utc>> = sqlx::query_scalar(
            "SELECT withdrawn_at FROM members WHERE id=$1 AND purged_at IS NULL
             AND withdrawn_at IS NOT NULL FOR UPDATE SKIP LOCKED",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(failed)?;
        if started.is_some_and(|t| is_retention_expired(t, now)) {
            purge_member(&mut tx, id, now).await?;
        }
    } else {
        purge_trash(&mut tx, id, now).await?;
    }
    tx.commit().await.map_err(failed)
}

pub async fn sweep(pool: &PgPool, now: DateTime<Utc>) -> Result<(), DomainError> {
    let mut result = Ok(());
    for (member, query) in [
        (
            false,
            "SELECT id FROM drive_items WHERE trashed_at<$1 ORDER BY trashed_at,id LIMIT $2",
        ),
        (
            true,
            "SELECT id FROM members WHERE purged_at IS NULL AND withdrawn_at<$1 ORDER BY withdrawn_at,id LIMIT $2",
        ),
    ] {
        let candidates: Vec<Uuid> = sqlx::query_scalar(query)
            .bind(expired_before(now))
            .bind(BATCH)
            .fetch_all(pool)
            .await
            .map_err(failed)?;
        for id in candidates {
            if let Err(err) = process(pool, id, member, now).await {
                result = Err(err);
            }
        }
    }
    result
}

pub async fn cleanup(
    pool: &PgPool,
    store: &dyn naru_core::application::ports::ObjectStore,
) -> Result<(), DomainError> {
    super::expiry_objects::drain(pool, store, false).await
}
