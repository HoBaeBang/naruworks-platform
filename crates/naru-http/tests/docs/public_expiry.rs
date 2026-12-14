//! 비회원 링크 시험의 임시 서버에서만 브라우저 동작과 워커 실행을 동기화한다.
use axum::{
    Router,
    extract::{Path, State},
    routing::post,
};
use chrono::{DateTime, Duration, Utc};
use naru_adapters::{persistence::expiry, storage::local::LocalObjectStore};
use naru_core::{application::ports::ObjectStore, domain::error::DomainError};
use sqlx::PgPool;
use uuid::Uuid;

pub(super) fn router(pool: PgPool, store: LocalObjectStore, owner: Uuid) -> Router {
    Router::new()
        .route("/api/test/expiry/{file}", post(expire))
        .with_state((pool, store, owner))
}

async fn expire(
    State((pool, store, owner)): State<(PgPool, LocalObjectStore, Uuid)>,
    Path(file): Path<Uuid>,
) -> &'static str {
    // 브라우저 요청으로 기록된 두 시각 중 하나만 있어야 한다. 워커와 독립적으로
    // PostgreSQL에서 서울 기준 시작일 + 30일의 자정을 계산한다.
    let (withdrawal, midnight, object): (bool, DateTime<Utc>, String) = sqlx::query_as(
        "SELECT m.withdrawn_at IS NOT NULL,
                (((coalesce(i.trashed_at, m.withdrawn_at) AT TIME ZONE 'Asia/Seoul')::date + 30)
                    ::timestamp AT TIME ZONE 'Asia/Seoul'), r.object_key
         FROM drive_items i JOIN members m ON m.id=i.owner_id
         JOIN drive_files f ON f.item_id=i.id JOIN file_revisions r ON r.id=f.current_revision_id
         JOIN public_file_links l ON l.file_id=i.id
         WHERE i.id=$1 AND m.id=$2 AND l.enabled AND l.download_allowed
           AND (i.trashed_at IS NULL) <> (m.withdrawn_at IS NULL)",
    )
    .bind(file)
    .bind(owner)
    .fetch_one(&pool)
    .await
    .unwrap();

    expiry::sweep(&pool, midnight - Duration::microseconds(1))
        .await
        .unwrap();
    let retained: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM public_file_links WHERE file_id=$1)
         AND NOT EXISTS(SELECT 1 FROM deletion_events WHERE target_id IN ($1,$2))",
    )
    .bind(file)
    .bind(owner)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(retained);
    assert!(!store.get_bytes(&object).await.unwrap().is_empty());

    expiry::sweep(&pool, midnight).await.unwrap();
    let purged: bool = sqlx::query_scalar(
        "SELECT NOT EXISTS(SELECT 1 FROM drive_items WHERE id=$1)
            AND NOT EXISTS(SELECT 1 FROM public_file_links WHERE file_id=$1)
            AND EXISTS(SELECT 1 FROM expiry_object_cleanup WHERE object_key=$3)
            AND EXISTS(SELECT 1 FROM deletion_events
                       WHERE target_id=$1 AND kind='drive_item_purged' AND occurred_at=$4)
            AND (NOT EXISTS(SELECT 1 FROM members WHERE id=$2)) = $5
            AND EXISTS(SELECT 1 FROM deletion_events
                       WHERE target_id=$2 AND kind='member_purged' AND occurred_at=$4) = $5",
    )
    .bind(file)
    .bind(owner)
    .bind(&object)
    .bind(midnight)
    .bind(withdrawal)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(purged);

    expiry::cleanup(&pool, &store).await.unwrap();
    let pending: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM expiry_object_cleanup WHERE object_key=$1)",
    )
    .bind(&object)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(pending, !cfg!(unix));
    if cfg!(unix) {
        assert!(matches!(
            store.get_bytes(&object).await,
            Err(DomainError::NotFound { .. })
        ));
    }
    if withdrawal { "withdrawal" } else { "trash" }
}
