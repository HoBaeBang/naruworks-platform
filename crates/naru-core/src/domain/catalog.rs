use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::domain::error::DomainError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Category {
    pub id: Uuid,
    pub name: String,
    pub sort_order: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceItem {
    pub id: Uuid,
    pub slug: String,
    pub name: String,
    pub category_id: Uuid,
    pub kind: String,
    pub visible: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegalDocumentKind {
    Terms,
    Privacy,
    Licenses,
}

impl LegalDocumentKind {
    pub fn parse(raw: &str) -> Result<Self, DomainError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "terms" => Ok(Self::Terms),
            "privacy" => Ok(Self::Privacy),
            "licenses" => Ok(Self::Licenses),
            _ => Err(DomainError::NotFound {
                code: "LEGAL_DOCUMENT_NOT_FOUND",
                message: "요청한 법적 문서를 찾을 수 없습니다.".to_string(),
            }),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Terms => "terms",
            Self::Privacy => "privacy",
            Self::Licenses => "licenses",
        }
    }
}

#[derive(Debug, Clone)]
pub struct LegalDocument {
    pub document: &'static str,
    pub language: &'static str,
    pub title: &'static str,
    pub body_markdown: &'static str,
}
