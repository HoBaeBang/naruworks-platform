use std::path::{Component, Path, PathBuf};

use async_trait::async_trait;
use bytes::Bytes;
use sha2::{Digest, Sha256};
use tokio::fs;
use uuid::Uuid;

use naru_core::application::ports::ObjectStore;
use naru_core::domain::error::DomainError;

/// 로컬 디스크 기반 ObjectStore 구현체 (임시 파일 기록 후 원자적 rename).
#[derive(Debug, Clone)]
pub struct LocalObjectStore {
    root: PathBuf,
}

impl LocalObjectStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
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

    async fn delete_if_exists(&self, key: &str) -> Result<(), DomainError> {
        let target = self.resolve_safe_path(key)?;
        match fs::remove_file(&target).await {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(DomainError::Internal(format!("객체 삭제 실패: {e}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
