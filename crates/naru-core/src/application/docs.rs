use async_trait::async_trait;
use uuid::Uuid;

use crate::domain::error::DomainError;

#[derive(Clone, Copy)]
pub struct DocumentAccess {
    pub document_id: Uuid,
    pub member_id: Uuid,
    pub session_id: Uuid,
}

#[derive(Clone, Copy)]
pub struct DocumentHead {
    pub head_seq: i64,
    pub can_edit: bool,
}

pub struct DocumentSnapshot {
    pub head: DocumentHead,
    pub file_id: Uuid,
    pub blocks: Vec<Paragraph>,
}

pub struct Paragraph {
    pub id: Uuid,
    pub text: String,
    pub last_seq: i64,
}

pub struct ReplaceParagraph {
    pub change_id: Uuid,
    pub block_id: Uuid,
    pub base_seq: i64,
    pub text: String,
}

impl ReplaceParagraph {
    pub fn validate(&self) -> Result<(), DomainError> {
        if self.base_seq < 0 || self.text.contains('\0') || self.text.len() > 65536 {
            return Err(DomainError::Unprocessable {
                code: "INVALID_PARAGRAPH",
                message: "기준 순번 또는 문단 내용이 유효하지 않습니다.".into(),
            });
        }
        Ok(())
    }

    // 다른 문단에 새 변경이 있어도 이 문단이 그대로면 저장할 수 있다.
    pub fn check_version(&self, last_seq: i64, head_seq: i64) -> Result<(), DomainError> {
        if !(last_seq..=head_seq).contains(&self.base_seq) {
            return Err(DomainError::Conflict {
                code: "DOC_RESYNC_REQUIRED",
                message: "문서를 다시 읽고 수정 내용을 확인해 주세요.".into(),
            });
        }
        Ok(())
    }
}

#[async_trait]
pub trait DocsRepository: Send + Sync {
    async fn head(&self, access: DocumentAccess) -> Result<DocumentHead, DomainError>;
    async fn snapshot(&self, access: DocumentAccess) -> Result<DocumentSnapshot, DomainError>;
    async fn apply(
        &self,
        access: DocumentAccess,
        change: ReplaceParagraph,
    ) -> Result<i64, DomainError>;
}
