//! 소유자에게 발행한 복원 버전의 읽기 전용 텍스트만 제공한다.
use super::*;
use naru_core::domain::sharing::{FILE_REVISION_RETENTION_DAYS, MAX_FILE_REVISIONS};
use std::collections::{HashMap, HashSet};
use tokio::sync::Semaphore;

#[path = "docs_version_archive.rs"]
mod archive;
#[path = "docs_restore.rs"]
mod restore;
#[path = "docs_restore_version.rs"]
mod restore_version;

// 업로드 원본 합계 32 MiB와 읽기용 표현을 고려한다. 큰 파일은 목록에 남긴다.
const MAX_ZIP: i64 = 64 * 1024 * 1024;
static READERS: Semaphore = Semaphore::const_new(2);

fn invalid() -> DomainError {
    DomainError::Unprocessable {
        code: "VERSION_UNAVAILABLE",
        message: "저장된 버전을 확인할 수 없습니다.".into(),
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Stored {
    info: SavedVersion,
    file: Uuid,
    document: Uuid,
    key: String,
    size: i64,
    digest: String,
}

struct History {
    title: String,
    head_seq: i64,
    thread_seq: i64,
    current: Option<Uuid>,
    versions: Vec<Stored>,
}

impl History {
    fn selected(&self, id: Uuid) -> Result<(&Stored, Option<&Stored>), DomainError> {
        let index = self
            .versions
            .iter()
            .position(|v| v.info.id == id)
            .ok_or_else(unavailable)?;
        let version = &self.versions[index];
        let previous = self
            .versions
            .get(index + 1)
            .filter(|p| p.info.number == version.info.number - 1);
        Ok((version, previous))
    }
}

impl PgDocsRepository {
    async fn retained(&self, access: DocumentAccess) -> Result<History, DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let result = self.retained_tx(&mut tx, access, false).await?;
        tx.commit().await.map_err(db_error)?;
        Ok(result)
    }

    async fn retained_tx(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        access: DocumentAccess,
        write: bool,
    ) -> Result<History, DomainError> {
        let (file, head) = self.authorize_document(tx, access, write).await?;
        if !head.is_owner {
            return Err(unavailable());
        }
        let document = access.document_id;
        let (title, thread_seq, pointer): (String, i64, Option<Uuid>) = sqlx::query_as(
            "SELECT i.name,d.thread_seq,f.current_revision_id FROM docs_documents d
             JOIN drive_items i ON i.id=d.file_id JOIN drive_files f ON f.item_id=i.id
             WHERE d.id=$1 FOR SHARE OF f",
        )
        .bind(document)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_error)?;
        // 발행 때와 같은 순위·기한을 적용한다. 다음 발행까지 남아 있는 만료본도 제외한다.
        let records = sqlx::query(
            "WITH ranked AS (
                SELECT r.id,r.revision_no,r.created_at,r.object_key,r.size_bytes,r.sha256,
                       p.title,p.snapshot_seq,p.thread_seq,
                       row_number() OVER (ORDER BY r.revision_no DESC) AS rank
                FROM file_revisions r JOIN docs_packages p ON p.revision_id=r.id
                WHERE r.file_id=$1 AND p.document_id=$2
             )
             SELECT * FROM ranked WHERE id=$3 OR
               (rank<=$4 AND created_at>=now()-make_interval(days=>$5))
             ORDER BY revision_no DESC",
        )
        .bind(file)
        .bind(document)
        .bind(pointer)
        .bind(MAX_FILE_REVISIONS as i64)
        .bind(FILE_REVISION_RETENTION_DAYS as i32)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_error)?;
        let versions: Vec<_> = records
            .into_iter()
            .map(|row| Stored {
                file,
                document,
                key: row.get("object_key"),
                size: row.get("size_bytes"),
                digest: row.get("sha256"),
                info: SavedVersion {
                    id: row.get("id"),
                    number: row.get("revision_no"),
                    created_at: row.get("created_at"),
                    title: row.get("title"),
                    snapshot_seq: row.get("snapshot_seq"),
                    thread_seq: row.get("thread_seq"),
                },
            })
            .collect();
        let current = pointer.filter(|id| versions.iter().any(|v| v.info.id == *id));
        Ok(History {
            title,
            head_seq: head.head_seq,
            thread_seq,
            current,
            versions,
        })
    }

    pub(super) async fn version_history(
        &self,
        access: DocumentAccess,
    ) -> Result<VersionHistory, DomainError> {
        let data = self.retained(access).await?;
        Ok(VersionHistory {
            title: data.title,
            head_seq: data.head_seq,
            thread_seq: data.thread_seq,
            current: data.current,
            versions: data.versions.into_iter().map(|v| v.info).collect(),
        })
    }

    async fn read_version(&self, stored: &Stored) -> Result<archive::Text, DomainError> {
        self.read_checked(stored, |text, _| Ok(text)).await
    }

    async fn read_checked<T: Send + 'static>(
        &self,
        stored: &Stored,
        decode: impl FnOnce(archive::Text, Vec<u8>) -> Result<T, DomainError> + Send + 'static,
    ) -> Result<T, DomainError> {
        if stored.key
            != format!(
                "docs-packages/{}/{}.naru-meta.zip",
                stored.document, stored.info.id
            )
            || !(1..=MAX_ZIP).contains(&stored.size)
        {
            return Err(invalid());
        }
        let permit = READERS.acquire().await.map_err(|_| invalid())?;
        let data = self
            .store
            .read_prefix(&stored.key, stored.size as usize + 1)
            .await
            .map_err(|_| invalid())?;
        let stored = stored.clone();
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let (text, json) = archive::verify(&data, &stored).ok_or_else(invalid)?;
            decode(text, json)
        })
        .await
        .map_err(|_| invalid())?
    }

    pub(super) async fn version_preview(
        &self,
        access: DocumentAccess,
        revision: Uuid,
    ) -> Result<VersionPreview, DomainError> {
        let history = self.retained(access).await?;
        let (selected, previous) = history.selected(revision)?;
        // 객체를 읽는 동안 문서를 잠그지 않는다. 비교본만 손상된 경우 선택한 버전은 제공한다.
        let mut text = self.read_version(selected).await?;
        let baseline = if let Some(before) = previous {
            self.read_version(before)
                .await
                .ok()
                .map(|old| (old, before.info.id))
        } else {
            None
        };
        let current = self.retained(access).await?;
        let (confirmed, neighbor) = current.selected(revision)?;
        if confirmed != selected {
            return Err(unavailable());
        }
        let changes = baseline
            .filter(|_| neighbor == previous)
            .map(|(old, id)| text.compare(old, id));
        Ok(VersionPreview {
            lines: text.lines,
            changes,
        })
    }
}
