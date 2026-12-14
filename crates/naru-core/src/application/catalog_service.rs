use std::sync::Arc;
use uuid::Uuid;

use crate::application::ports::CatalogRepository;
use crate::domain::auth::Language;
use crate::domain::catalog::{Category, LegalDocument, LegalDocumentKind, ServiceItem};
use crate::domain::error::DomainError;

pub struct CatalogService {
    catalog_repo: Arc<dyn CatalogRepository>,
}

impl CatalogService {
    pub fn new(catalog_repo: Arc<dyn CatalogRepository>) -> Self {
        Self { catalog_repo }
    }

    pub async fn revision(&self) -> Result<Uuid, DomainError> {
        self.catalog_repo.revision().await
    }

    pub async fn list_categories(&self) -> Result<(Uuid, Vec<Category>), DomainError> {
        self.catalog_repo.list_categories().await
    }

    pub async fn list_visible_services(&self) -> Result<(Uuid, Vec<ServiceItem>), DomainError> {
        self.catalog_repo.list_visible_services().await
    }

    pub fn get_legal_document(kind: LegalDocumentKind, lang: Language) -> LegalDocument {
        match (kind, lang) {
            (LegalDocumentKind::Terms, Language::Ko) => LegalDocument {
                document: "terms",
                language: "ko",
                title: "NaruWorks 이용약관",
                body_markdown: "# NaruWorks 이용약관 (초안)\n\n본 서비스는 Google 계정 기반 통합 로그인과 나루 드라이브 및 연동 오픈소스 이용 환경을 제공합니다. 정식 배포 전 최종 법률 검토 문안으로 갱신됩니다.",
            },
            (LegalDocumentKind::Terms, Language::En) => LegalDocument {
                document: "terms",
                language: "en",
                title: "NaruWorks Terms of Service",
                body_markdown: "# NaruWorks Terms of Service (Draft)\n\nNaruWorks provides Google-based unified sign-in, Naru Drive, and integrated open-source apps. Final legal text will be published prior to public release.",
            },
            (LegalDocumentKind::Privacy, Language::Ko) => LegalDocument {
                document: "privacy",
                language: "ko",
                title: "NaruWorks 개인정보처리방침",
                body_markdown: "# NaruWorks 개인정보처리방침 (초안)\n\nGoogle 로그인 식별자, 이름, 이메일, 프로필 사진 및 서비스 이용 설정만 처리하며 탈퇴 시 Asia/Seoul 기준 30일 보관 후 영구 삭제합니다.",
            },
            (LegalDocumentKind::Privacy, Language::En) => LegalDocument {
                document: "privacy",
                language: "en",
                title: "NaruWorks Privacy Policy",
                body_markdown: "# NaruWorks Privacy Policy (Draft)\n\nWe process only your Google subject ID, name, email, profile photo, and app preferences. Withdrawn accounts are retained for 30 calendar days (Asia/Seoul) before permanent deletion.",
            },
            (LegalDocumentKind::Licenses, Language::Ko) => LegalDocument {
                document: "licenses",
                language: "ko",
                title: "오픈소스 라이선스 고지",
                body_markdown: "# 오픈소스 라이선스 고지\n\nNaruWorks는 Litpage, Rust(Axum·Tokio·SQLx), React, Vite, Tailwind CSS 등 오픈소스 소프트웨어를 사용하며 각 프로젝트의 라이선스 조건을 준수합니다.",
            },
            (LegalDocumentKind::Licenses, Language::En) => LegalDocument {
                document: "licenses",
                language: "en",
                title: "Open Source Licenses",
                body_markdown: "# Open Source Licenses\n\nNaruWorks uses open-source software including Litpage, Rust (Axum, Tokio, SQLx), React, Vite, and Tailwind CSS under their respective licenses.",
            },
        }
    }
}
