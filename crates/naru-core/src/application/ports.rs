use async_trait::async_trait;
use bytes::Bytes;
use chrono::{DateTime, Utc};

use crate::domain::error::DomainError;

/// 시스템 시각 주입 포트 (단위 테스트에서 시간 경계 결정적 검증용).
pub trait Clock: Send + Sync {
    fn now(&self) -> DateTime<Utc>;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}

/// 저장소 추상화 포트 (1차: 로컬 FS, 추후 S3/MinIO 교체 가능).
#[async_trait]
pub trait ObjectStore: Send + Sync {
    async fn put_bytes(&self, key: &str, data: Bytes) -> Result<String, DomainError>;
    async fn get_bytes(&self, key: &str) -> Result<Bytes, DomainError>;
    async fn delete_if_exists(&self, key: &str) -> Result<(), DomainError>;
}
