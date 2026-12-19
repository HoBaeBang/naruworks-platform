//! 현재 발행본의 변경을 확인하고, 원본 첨부와 읽기용 변환의 범위를 대조한다.
use super::{Document, DomainError, ObjectStore, Sha256, Uuid, failed};
use futures_util::StreamExt;
use sha2::Digest;
use sqlx::{Postgres, Transaction};

fn damaged(reason: &'static str) -> DomainError {
    // 저장소 오류에는 객체 경로가 포함될 수 있다. 고정된 사유만 기록한다.
    tracing::warn!(reason, "나루닥스 복원 파일 발행 보류");
    DomainError::Internal(reason.into())
}

#[derive(sqlx::FromRow, PartialEq)]
pub(super) struct Published {
    id: Uuid,
    document_id: Option<Uuid>,
    object_key: String,
    size_bytes: i64,
    sha256: String,
}

// 최초 발행 전에는 일반 드라이브 리비전만 있거나 리비전이 없을 수 있다.
// 발행 이력이 있으면 포인터가 빠지거나 이전 버전으로 바뀐 경우도 중단한다.
pub(super) async fn latest(
    tx: &mut Transaction<'_, Postgres>,
    file: Uuid,
    document: Uuid,
    pointer: Option<Uuid>,
) -> Result<Option<Published>, DomainError> {
    let latest = sqlx::query_as::<_, Published>(
        "SELECT r.id,p.document_id,r.object_key,r.size_bytes,r.sha256
         FROM file_revisions r LEFT JOIN docs_packages p ON p.revision_id=r.id
         WHERE r.file_id=$1 AND (p.revision_id IS NOT NULL OR r.object_key LIKE 'docs-packages/%')
         ORDER BY r.revision_no DESC LIMIT 1 FOR SHARE OF r",
    )
    .bind(file)
    .fetch_optional(&mut **tx)
    .await
    .map_err(failed)?;
    if let Some(saved) = &latest
        && (Some(saved.id) != pointer
            || saved.document_id != Some(document)
            || saved.object_key != format!("docs-packages/{document}/{}.naru-meta.zip", saved.id))
    {
        return Err(damaged("현재 발행본의 문서 또는 버전이 일치하지 않습니다."));
    }
    Ok(latest)
}

impl Published {
    // 객체를 읽는 동안 DB 잠금을 잡지 않고, 이전 ZIP 전체를 메모리에 적재하지 않는다.
    pub(super) async fn verify(&self, store: &dyn ObjectStore) -> Result<(), DomainError> {
        let unreadable = |_| damaged("현재 발행본이 없거나 읽을 수 없습니다.");
        let mut stream = store
            .get_stream(&self.object_key)
            .await
            .map_err(unreadable)?;
        let mut left = self.size_bytes;
        let mut digest = Sha256::new();
        while let Some(chunk) = stream.next().await {
            let bytes = chunk.map_err(unreadable)?;
            if left < bytes.len() as i64 {
                return Err(damaged("현재 발행본의 크기가 다릅니다."));
            }
            left -= bytes.len() as i64;
            digest.update(bytes);
        }
        if left != 0 || hex::encode(digest.finalize()) != self.sha256 {
            return Err(damaged("현재 발행본의 크기 또는 해시가 다릅니다."));
        }
        Ok(())
    }
}

pub(super) async fn originals(
    store: &dyn ObjectStore,
    doc: &Document,
    keys: Vec<String>,
) -> Result<Vec<bytes::Bytes>, DomainError> {
    if doc.attachments.len() != keys.len() {
        return Err(damaged("첨부 원본 목록이 일치하지 않습니다."));
    }
    let mut originals = Vec::with_capacity(keys.len());
    for (file, key) in doc.attachments.iter().zip(keys) {
        if key != format!("docs-packages/{}/attachments/{}", doc.document_id, file.id)
            || !(1..=naru_core::application::docs::MAX_ATTACHMENT_BYTES as i64).contains(&file.size)
        {
            return Err(damaged("첨부 원본의 위치 또는 크기가 잘못되었습니다."));
        }
        let data = store
            .read_prefix(&key, file.size as usize + 1)
            .await
            .map_err(|_| damaged("첨부 원본이 없거나 읽을 수 없습니다."))?;
        if data.len() as i64 != file.size || super::hash(&data) != file.sha256 {
            return Err(damaged("첨부 원본의 크기 또는 해시가 다릅니다."));
        }
        originals.push(data);
    }
    Ok(originals)
}
