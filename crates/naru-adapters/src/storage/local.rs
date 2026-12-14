use std::path::{Component, Path, PathBuf};

use async_trait::async_trait;
use bytes::Bytes;
use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use tokio::fs;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_util::io::ReaderStream;
use uuid::Uuid;

use naru_core::application::ports::{
    InputByteStream, ObjectStore, OutputByteStream, UploadPartRecord,
};
use naru_core::domain::drive::StoredObjectMeta;
use naru_core::domain::error::DomainError;
use naru_core::domain::sharing::{RasterSource, ScreenPreview};

// 조립 도중 읽기·쓰기 오류나 요청 취소가 발생해도 미확정 파일을 남기지 않는다.
struct PendingAssembly(Option<PathBuf>);

impl Drop for PendingAssembly {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// 로컬 디스크 기반 스트리밍 ObjectStore 구현체 (임시 파일 기록 후 원자적 rename).
#[derive(Debug, Clone)]
pub struct LocalObjectStore {
    root: PathBuf,
}

impl LocalObjectStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// 일반 파일 정리는 저장소 루트 아래의 심볼릭 링크를 따라가지 않는다.
    #[cfg(unix)]
    pub(crate) async fn delete_revision_object(
        &self,
        owner: Uuid,
        object: Uuid,
    ) -> std::io::Result<()> {
        use rustix::fs::{AtFlags, Mode, OFlags, open, openat, unlinkat};
        let root = self.root.clone();
        tokio::task::spawn_blocking(move || {
            let flags = OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::RDONLY | OFlags::NOFOLLOW;
            let root = open(root, flags, Mode::empty())?;
            let objects = openat(root, "objects", flags, Mode::empty())?;
            let dir = openat(objects, owner.to_string(), flags, Mode::empty())?;
            // 마운트 장애와 구분하기 위해 상위 디렉터리를 모두 연 경우에만 멱등 성공으로 본다.
            match unlinkat(dir, object.to_string(), AtFlags::empty()) {
                Ok(()) | Err(rustix::io::Errno::NOENT) => Ok(()),
                Err(err) => Err(err.into()),
            }
        })
        .await?
    }

    #[cfg(not(unix))]
    pub(crate) async fn delete_revision_object(&self, _: Uuid, _: Uuid) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    fn resolve_safe_path(&self, key: &str) -> Result<PathBuf, DomainError> {
        let rel = Path::new(key);
        if key.is_empty() || rel.is_absolute() {
            return Err(DomainError::InvalidRequest {
                code: "INVALID_OBJECT_KEY",
                message: "유효하지 않은 객체 경로입니다.".to_string(),
            });
        }
        for comp in rel.components() {
            if matches!(
                comp,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            ) {
                return Err(DomainError::InvalidRequest {
                    code: "INVALID_OBJECT_KEY",
                    message: "상위 경로 탐색은 허용되지 않습니다.".to_string(),
                });
            }
        }
        Ok(self.root.join(rel))
    }

    pub(super) async fn open_object(&self, key: &str) -> Result<fs::File, DomainError> {
        fs::File::open(self.resolve_safe_path(key)?)
            .await
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::NotFound {
                    DomainError::NotFound {
                        code: "OBJECT_NOT_FOUND",
                        message: "요청한 파일을 찾을 수 없습니다.".into(),
                    }
                } else {
                    DomainError::Internal(format!("객체 열기 실패: {e}"))
                }
            })
    }

    fn upload_dir(&self, upload_id: Uuid) -> PathBuf {
        self.root.join(".uploads").join(upload_id.to_string())
    }

    async fn stream_to_target<'a>(
        &self,
        target: &Path,
        mut stream: InputByteStream<'a>,
        max_bytes: u64,
    ) -> Result<(u64, String), DomainError> {
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .await
                .map_err(|e| DomainError::Internal(format!("저장소 폴더 생성 실패: {e}")))?;
        }

        let tmp_dir = self.root.join(".tmp");
        fs::create_dir_all(&tmp_dir)
            .await
            .map_err(|e| DomainError::Internal(format!("임시 폴더 생성 실패: {e}")))?;
        let tmp_path = tmp_dir.join(format!("{}.part", Uuid::new_v4()));

        let mut file = fs::File::create(&tmp_path)
            .await
            .map_err(|e| DomainError::Internal(format!("임시 파일 생성 실패: {e}")))?;

        let mut hasher = Sha256::new();
        let mut total: u64 = 0;

        while let Some(chunk_res) = stream.next().await {
            let chunk = match chunk_res {
                Ok(c) => c,
                Err(err) => {
                    drop(file);
                    let _ = fs::remove_file(&tmp_path).await;
                    return Err(err);
                }
            };
            if chunk.is_empty() {
                continue;
            }
            total = total.saturating_add(chunk.len() as u64);
            if total > max_bytes {
                drop(file);
                let _ = fs::remove_file(&tmp_path).await;
                return Err(DomainError::PayloadTooLarge {
                    code: "FILE_TOO_LARGE",
                    message: "파일 크기가 최대 한도(1 GiB)를 초과했습니다.".to_string(),
                });
            }
            hasher.update(&chunk);
            if let Err(e) = file.write_all(&chunk).await {
                drop(file);
                let _ = fs::remove_file(&tmp_path).await;
                return Err(DomainError::Internal(format!("임시 파일 쓰기 실패: {e}")));
            }
        }

        if total == 0 {
            drop(file);
            let _ = fs::remove_file(&tmp_path).await;
            return Err(DomainError::Unprocessable {
                code: "EMPTY_FILE",
                message: "0바이트 파일은 올릴 수 없습니다.".to_string(),
            });
        }

        if let Err(e) = file.flush().await {
            drop(file);
            let _ = fs::remove_file(&tmp_path).await;
            return Err(DomainError::Internal(format!("파일 flush 실패: {e}")));
        }
        drop(file);

        if let Err(e) = fs::rename(&tmp_path, target).await {
            let _ = fs::remove_file(&tmp_path).await;
            return Err(DomainError::Internal(format!("객체 확정 실패: {e}")));
        }

        Ok((total, hex::encode(hasher.finalize())))
    }
}

#[async_trait]
impl ObjectStore for LocalObjectStore {
    async fn put_bytes(&self, key: &str, data: Bytes) -> Result<String, DomainError> {
        let target = self.resolve_safe_path(key)?;
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .await
                .map_err(|e| DomainError::Internal(format!("저장소 폴더 생성 실패: {e}")))?;
        }

        let tmp_dir = self.root.join(".tmp");
        fs::create_dir_all(&tmp_dir)
            .await
            .map_err(|e| DomainError::Internal(format!("임시 폴더 생성 실패: {e}")))?;
        let tmp_path = tmp_dir.join(format!("{}.part", Uuid::new_v4()));

        let digest = hex::encode(Sha256::digest(&data));
        if let Err(e) = fs::write(&tmp_path, &data).await {
            let _ = fs::remove_file(&tmp_path).await;
            return Err(DomainError::Internal(format!("임시 파일 쓰기 실패: {e}")));
        }

        if let Err(e) = fs::rename(&tmp_path, &target).await {
            let _ = fs::remove_file(&tmp_path).await;
            return Err(DomainError::Internal(format!("객체 확정 실패: {e}")));
        }

        Ok(digest)
    }

    async fn get_bytes(&self, key: &str) -> Result<Bytes, DomainError> {
        let target = self.resolve_safe_path(key)?;
        match fs::read(&target).await {
            Ok(vec) => Ok(Bytes::from(vec)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(DomainError::NotFound {
                code: "OBJECT_NOT_FOUND",
                message: "요청한 파일을 찾을 수 없습니다.".to_string(),
            }),
            Err(e) => Err(DomainError::Internal(format!("객체 읽기 실패: {e}"))),
        }
    }

    async fn read_prefix(&self, key: &str, limit: usize) -> Result<Bytes, DomainError> {
        let file = self.open_object(key).await?;
        let mut buf = Vec::with_capacity(limit);
        file.take(limit as u64)
            .read_to_end(&mut buf)
            .await
            .map_err(|_| DomainError::Internal("미리보기 읽기 실패".into()))?;
        Ok(buf.into())
    }

    async fn render_preview(
        &self,
        key: &str,
        source: RasterSource,
    ) -> Result<ScreenPreview, DomainError> {
        let path = self.resolve_safe_path(key)?;
        super::preview::render(path, source).await
    }

    #[cfg(unix)]
    async fn delete_if_exists(&self, key: &str) -> Result<(), DomainError> {
        use rustix::fs::{AtFlags, Mode, OFlags, open, openat, unlinkat};
        self.resolve_safe_path(key)?;
        let root = self.root.clone();
        let relative = PathBuf::from(key);
        let result = tokio::task::spawn_blocking(move || {
            let flags = OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::RDONLY;
            let mut dir = open(root, flags, Mode::empty())?;
            let upload_part =
                relative.starts_with(".uploads") && relative.components().count() == 3;
            let mut parts = relative.components().enumerate().peekable();
            while let Some((depth, part)) = parts.next() {
                let Component::Normal(segment) = part else {
                    return Err(rustix::io::Errno::INVAL);
                };
                if parts.peek().is_none() {
                    // 상위 경로까지 확인해야 마운트 장애를 삭제 완료로 오인하지 않는다.
                    return match unlinkat(dir, segment, AtFlags::empty()) {
                        Ok(()) | Err(rustix::io::Errno::NOENT) => Ok(()),
                        Err(err) => Err(err),
                    };
                }
                dir = match openat(dir, segment, flags, Mode::empty()) {
                    // 업로드 완료·취소는 세션 폴더까지 없앤다. 루트와 .uploads는 반드시 확인한다.
                    Err(rustix::io::Errno::NOENT) if upload_part && depth == 1 => return Ok(()),
                    result => result?,
                };
            }
            Err(rustix::io::Errno::INVAL)
        })
        .await
        .map_err(|_| DomainError::Internal("객체 삭제 작업 중단".into()))?;
        result.map_err(|_| DomainError::Internal("객체 삭제 실패".into()))
    }

    #[cfg(not(unix))]
    async fn delete_if_exists(&self, key: &str) -> Result<(), DomainError> {
        let target = self.resolve_safe_path(key)?;
        match fs::remove_file(&target).await {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(DomainError::Internal(format!("객체 삭제 실패: {e}"))),
        }
    }

    async fn put_stream<'a>(
        &self,
        key: &str,
        stream: InputByteStream<'a>,
        max_bytes: u64,
    ) -> Result<StoredObjectMeta, DomainError> {
        let target = self.resolve_safe_path(key)?;
        let (size_bytes, sha256) = self.stream_to_target(&target, stream, max_bytes).await?;
        Ok(StoredObjectMeta {
            object_key: key.to_string(),
            size_bytes,
            sha256,
        })
    }

    async fn get_stream(&self, key: &str) -> Result<OutputByteStream, DomainError> {
        let file = self.open_object(key).await?;
        let stream = ReaderStream::with_capacity(file, 64 * 1024)
            .map(|res| res.map_err(|e| DomainError::Internal(format!("파일 스트림 오류: {e}"))));
        Ok(Box::pin(stream))
    }

    async fn put_part<'a>(
        &self,
        upload_id: Uuid,
        part_number: i32,
        stream: InputByteStream<'a>,
        max_part_bytes: u64,
    ) -> Result<StoredObjectMeta, DomainError> {
        let part_key = format!(".uploads/{upload_id}/part-{part_number:05}");
        let target = self
            .upload_dir(upload_id)
            .join(format!("part-{part_number:05}"));
        let (size_bytes, sha256) = self
            .stream_to_target(&target, stream, max_part_bytes)
            .await?;
        Ok(StoredObjectMeta {
            object_key: part_key,
            size_bytes,
            sha256,
        })
    }

    async fn assemble_parts(
        &self,
        upload_id: Uuid,
        parts: &[UploadPartRecord],
        dest_key: &str,
        max_total_bytes: u64,
    ) -> Result<StoredObjectMeta, DomainError> {
        let dest_path = self.resolve_safe_path(dest_key)?;
        if let Some(parent) = dest_path.parent() {
            fs::create_dir_all(parent)
                .await
                .map_err(|e| DomainError::Internal(format!("저장소 폴더 생성 실패: {e}")))?;
        }

        let tmp_dir = self.root.join(".tmp");
        fs::create_dir_all(&tmp_dir)
            .await
            .map_err(|e| DomainError::Internal(format!("임시 폴더 생성 실패: {e}")))?;
        let tmp_path = tmp_dir.join(format!("{}.assembled", Uuid::new_v4()));

        let mut pending = PendingAssembly(Some(tmp_path.clone()));
        let mut out_file = fs::File::create(&tmp_path)
            .await
            .map_err(|e| DomainError::Internal(format!("조립 임시 파일 생성 실패: {e}")))?;

        let mut hasher = Sha256::new();
        let mut total: u64 = 0;
        let mut buf = vec![0u8; 64 * 1024];

        for part in parts {
            let part_num = part.number;
            let mut part_hash = Sha256::new();
            let start = total;
            let part_path = self
                .upload_dir(upload_id)
                .join(format!("part-{part_num:05}"));
            let mut part_file = match fs::File::open(&part_path).await {
                Ok(f) => f,
                Err(_) => {
                    return Err(DomainError::Unprocessable {
                        code: "MISSING_UPLOAD_PART",
                        message: "누락된 업로드 파트가 있어 완료할 수 없습니다.".to_string(),
                    });
                }
            };

            loop {
                let n = part_file
                    .read(&mut buf)
                    .await
                    .map_err(|e| DomainError::Internal(format!("파트 읽기 실패: {e}")))?;
                if n == 0 {
                    break;
                }
                total = total.saturating_add(n as u64);
                if total > max_total_bytes {
                    return Err(DomainError::PayloadTooLarge {
                        code: "FILE_TOO_LARGE",
                        message: "파일 크기가 최대 한도(1 GiB)를 초과했습니다.".to_string(),
                    });
                }
                part_hash.update(&buf[..n]);
                hasher.update(&buf[..n]);
                out_file
                    .write_all(&buf[..n])
                    .await
                    .map_err(|e| DomainError::Internal(format!("조립 파일 쓰기 실패: {e}")))?;
            }
            if total - start != part.size_bytes as u64 {
                return Err(DomainError::Unprocessable {
                    code: "UPLOAD_SIZE_MISMATCH",
                    message: "저장된 파트의 크기가 전송 기록과 다릅니다.".into(),
                });
            }
            if hex::encode(part_hash.finalize()) != part.sha256 {
                return Err(DomainError::Unprocessable {
                    code: "UPLOAD_PART_MISMATCH",
                    message: "저장된 파트의 내용이 전송 기록과 다릅니다.".into(),
                });
            }
        }

        if total == 0 {
            return Err(DomainError::Unprocessable {
                code: "EMPTY_FILE",
                message: "0바이트 파일은 올릴 수 없습니다.".to_string(),
            });
        }

        out_file
            .flush()
            .await
            .map_err(|e| DomainError::Internal(format!("조립 파일 flush 실패: {e}")))?;
        drop(out_file);

        fs::rename(&tmp_path, &dest_path)
            .await
            .map_err(|e| DomainError::Internal(format!("조립 객체 확정 실패: {e}")))?;
        pending.0 = None;

        Ok(StoredObjectMeta {
            object_key: dest_key.to_string(),
            size_bytes: total,
            sha256: hex::encode(hasher.finalize()),
        })
    }

    async fn cleanup_upload_parts(&self, upload_id: Uuid) -> Result<(), DomainError> {
        let dir = self.upload_dir(upload_id);
        match fs::remove_dir_all(&dir).await {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(DomainError::Internal(format!(
                "파트 디렉토리 정리 실패: {e}"
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::stream;

    #[tokio::test]
    async fn preview_reads_only_a_bounded_prefix() {
        use naru_core::domain::sharing::MAX_SCREEN_TEXT_PREVIEW_BYTES;
        let base = std::env::temp_dir().join(format!("naru-preview-{}", Uuid::new_v4()));
        fs::create_dir_all(&base).await.unwrap();
        let file = fs::File::create(base.join("large")).await.unwrap();
        file.set_len(1 << 30).await.unwrap();
        let store = LocalObjectStore::new(&base);
        let prefix = store
            .read_prefix("large", MAX_SCREEN_TEXT_PREVIEW_BYTES)
            .await
            .unwrap();
        assert_eq!(prefix.len(), 256 * 1024);
        assert!(store.read_prefix("../large", 8).await.is_err());
        fs::remove_dir_all(base).await.unwrap();
    }

    #[tokio::test]
    async fn put_get_delete_and_reject_traversal() {
        let base = std::env::temp_dir().join(format!("naru-store-test-{}", Uuid::new_v4()));
        let store = LocalObjectStore::new(&base);

        let hash = store
            .put_bytes("files/sample.txt", Bytes::from_static(b"hello naru"))
            .await
            .unwrap();
        assert_eq!(hash.len(), 64);

        let loaded = store.get_bytes("files/sample.txt").await.unwrap();
        assert_eq!(loaded, Bytes::from_static(b"hello naru"));

        assert!(store.get_bytes("../etc/passwd").await.is_err());

        store.delete_if_exists("files/sample.txt").await.unwrap();
        assert!(store.get_bytes("files/sample.txt").await.is_err());

        let _ = fs::remove_dir_all(&base).await;
    }

    #[tokio::test]
    async fn put_stream_enforces_limits_and_cleans_tmp_files() {
        let base = std::env::temp_dir().join(format!("naru-stream-test-{}", Uuid::new_v4()));
        let store = LocalObjectStore::new(&base);

        // 0바이트 거부
        let empty_stream: InputByteStream<'_> = Box::pin(stream::empty());
        assert!(matches!(
            store.put_stream("objects/empty", empty_stream, 1024).await,
            Err(DomainError::Unprocessable {
                code: "EMPTY_FILE",
                ..
            })
        ));

        // 한도 초과 거부
        let big_stream: InputByteStream<'_> = Box::pin(stream::iter(vec![
            Ok(Bytes::from(vec![b'a'; 600])),
            Ok(Bytes::from(vec![b'b'; 600])),
        ]));
        assert!(matches!(
            store.put_stream("objects/big", big_stream, 1024).await,
            Err(DomainError::PayloadTooLarge { .. })
        ));

        // 임시 파일이 남지 않았는지 확인
        let mut entries = fs::read_dir(base.join(".tmp")).await.unwrap();
        assert!(entries.next_entry().await.unwrap().is_none());

        let _ = fs::remove_dir_all(&base).await;
    }
}
