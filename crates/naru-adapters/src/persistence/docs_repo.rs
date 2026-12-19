use std::sync::Arc;

use async_trait::async_trait;
use naru_core::application::docs::inline::{self, InlineMark};
use naru_core::application::docs::{
    Attachment, FileCell, FileUpload, ImageDescription, MAX_ATTACHMENT_BYTES, Media, PdfPage,
};
use naru_core::application::docs::{
    DocsRepository, DocumentAccess, DocumentHead, DocumentOutline, DocumentSnapshot, OutlinePage,
    Paragraph, ParagraphChange, TextRange, resync,
};
use naru_core::application::docs::{TableCells, validate_table};
use naru_core::application::docs::{is_source, validate_source};
use naru_core::application::ports::{Clock, ObjectStore};
#[path = "docs_attachments.rs"]
mod attachments;
#[path = "docs_comment_mentions.rs"]
mod comment_mentions;
#[path = "docs_access_requests.rs"]
mod requests;
#[path = "docs_suggestions.rs"]
mod suggestion_store;
#[path = "docs_threads.rs"]
mod thread_store;
use naru_core::application::docs::requests::{
    ApplicantAction, PendingRequest, Permission, RequestStatus,
};
use naru_core::application::docs::suggestions;
use naru_core::application::docs::threads;
#[path = "docs_columns.rs"]
mod columns;
#[path = "docs_repeat.rs"]
pub mod docs_repeat;
#[path = "docs_forms.rs"]
mod forms;
#[path = "docs_notifications.rs"]
mod notifications;
#[path = "docs_presence.rs"]
mod presence;
use naru_core::application::docs::reminders;
use naru_core::application::docs::{LiveMember, LivePeer};
#[path = "docs_reminders.rs"]
mod reminder_store;
#[path = "docs_subscriptions.rs"]
mod subscriptions;
use naru_core::application::docs::{NoticeTarget, Subscription};
#[path = "docs_search.rs"]
mod search;
use naru_core::application::docs::{SearchHit, SearchRequest};
#[path = "docs_rows.rs"]
mod rows;
use naru_core::application::docs::forms as form;
use naru_core::domain::error::DomainError;
use naru_core::domain::session::is_session_expired;
use sha2::{Digest, Sha256};
use sqlx::types::Json;
use sqlx::{PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

#[path = "docs_mentions.rs"]
mod mentions;
use naru_core::application::docs::{BlockApproval, BlockChange, BlockOperation, MentionTarget};
#[path = "docs_blocks.rs"]
mod blocks;
#[path = "docs_history.rs"]
mod history;
#[path = "docs_database_links.rs"]
mod links;
#[path = "docs_pages.rs"]
pub(crate) mod pages;
#[path = "docs_properties.rs"]
pub(crate) mod properties;
#[path = "docs_synced.rs"]
mod synced;
use super::drive_repo::PgDriveRepository;
use super::sharing_repo::PgSharingRepository;
#[path = "docs_conflicts.rs"]
mod conflicts;
#[path = "docs_guide.rs"]
mod guide;
#[path = "docs_public_reading.rs"]
mod public_reading;
#[path = "docs_versions.rs"]
mod versions;
use naru_core::application::docs::reading;
use naru_core::application::docs::{
    ParagraphReview, Readership, RestoreParagraph, SavedVersion, VersionCounts, VersionHistory,
    VersionLine, VersionPreview, VersionReview,
};
#[path = "docs_home.rs"]
mod home;
#[path = "docs_page_styles.rs"]
mod page_styles;
#[path = "docs_wiki.rs"]
mod wiki;
use naru_core::application::docs::{DocsHome, HomeDocument, StorageFolder, templates};
use naru_core::domain::auth::Language;
use naru_core::domain::auth::SessionRecord;
use naru_core::domain::drive::{resolve_conflict_name, validate_entry_name};

pub struct PgDocsRepository {
    pool: PgPool,
    clock: Arc<dyn Clock>,
    store: Arc<dyn ObjectStore>,
}

fn db_error(error: sqlx::Error) -> DomainError {
    if error.as_database_error().and_then(|db| db.constraint()) == Some("docs_conflict_reserved") {
        return DomainError::Conflict {
            code: "CHANGE_ID_REUSED",
            message: "이미 충돌로 거절한 변경입니다.".into(),
        };
    }
    DomainError::Internal("나루닥스 저장소 처리 실패".into())
}

fn unavailable() -> DomainError {
    DomainError::NotFound {
        code: "DOCUMENT_UNAVAILABLE",
        message: "열 수 없는 문서입니다.".into(),
    }
}

fn name_conflict() -> DomainError {
    DomainError::Conflict {
        code: "NAME_CONFLICT",
        message: "같은 이름의 항목이 있습니다.".into(),
    }
}
fn entry_error(e: sqlx::Error) -> DomainError {
    if e.as_database_error()
        .is_some_and(|d| d.is_unique_violation())
    {
        name_conflict()
    } else {
        db_error(e)
    }
}
impl PgDocsRepository {
    async fn authorize_member(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        session: &SessionRecord,
    ) -> Result<(), DomainError> {
        let row = sqlx::query(
            "SELECT s.login_started_at,s.last_activity_at FROM sessions s
             JOIN members m ON m.id=s.member_id
             JOIN services svc ON svc.slug='naru-docs' AND svc.kind='native' AND svc.visible
             WHERE s.id=$1 AND m.id=$2 AND NOT m.suspended AND m.withdrawn_at IS NULL
             FOR SHARE OF m,svc,s",
        )
        .bind(session.id)
        .bind(session.member_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_error)?
        .ok_or_else(unavailable)?;
        if is_session_expired(
            row.get("login_started_at"),
            row.get("last_activity_at"),
            self.clock.now(),
        ) {
            return Err(unavailable());
        }
        Ok(())
    }

    async fn active_folder(
        tx: &mut Transaction<'_, Postgres>,
        owner: Uuid,
        id: Uuid,
    ) -> Result<Option<StorageFolder>, DomainError> {
        let name=sqlx::query_scalar::<_,String>("SELECT name FROM drive_items WHERE id=$1 AND owner_id=$2 AND kind='folder' AND trashed_at IS NULL FOR SHARE")
            .bind(id).bind(owner).fetch_optional(&mut **tx).await.map_err(db_error)?;
        if let Some(name) = name
            && PgSharingRepository::is_item_active_chain_tx(tx, id).await?
        {
            return Ok(Some(StorageFolder { id, name }));
        }
        Ok(None)
    }

    async fn select_folder(
        tx: &mut Transaction<'_, Postgres>,
        owner: Uuid,
        folder: Option<Uuid>,
    ) -> Result<StorageFolder, DomainError> {
        let id = if let Some(id) = folder {
            id
        } else {
            sqlx::query(
                "INSERT INTO drive_items(id,owner_id,kind,name)
                  VALUES(gen_random_uuid(),$1,'folder','naru-docs') ON CONFLICT DO NOTHING",
            )
            .bind(owner)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?;
            sqlx::query_scalar("SELECT id FROM drive_items WHERE owner_id=$1 AND parent_id IS NULL AND name='naru-docs' AND kind='folder' AND trashed_at IS NULL")
                .bind(owner).fetch_optional(&mut **tx).await.map_err(db_error)?.ok_or_else(name_conflict)?
        };
        let folder = Self::active_folder(tx, owner, id)
            .await?
            .ok_or_else(unavailable)?;
        sqlx::query(
            "INSERT INTO docs_storage_folders(member_id,folder_item_id) VALUES($1,$2)
              ON CONFLICT(member_id) DO UPDATE SET folder_item_id=EXCLUDED.folder_item_id",
        )
        .bind(owner)
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
        Ok(folder)
    }

    pub fn new(pool: PgPool, clock: Arc<dyn Clock>, store: Arc<dyn ObjectStore>) -> Self {
        Self { pool, clock, store }
    }

    // 문서 잠금 안에서 같은 문단에 승인된 범위만 순서대로 반영한다.
    async fn rebase(
        tx: &mut Transaction<'_, Postgres>,
        id: Uuid,
        change: &ParagraphChange,
        last_seq: i64,
    ) -> Result<Option<TextRange>, DomainError> {
        let mut range = change.range.ok_or_else(resync)?;
        if last_seq <= change.base_seq {
            return Ok(Some(range));
        }
        // 전체 복원은 모든 블록의 공통 경계다. 이전 순번의 삽입을 새 본문에 붙이지 않는다.
        let restored: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM docs_changes WHERE document_id=$1 AND seq>$2
             AND block_operation::jsonb->>'action'='restoreVersion')",
        )
        .bind(id)
        .bind(change.base_seq)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_error)?;
        if restored {
            return Ok(None);
        }
        // 페이지 명령은 기준 블록의 본문과 무관하므로 문자 좌표를 보정할 때 제외한다.
        const MAX_HISTORY: usize = 256;
        let rows = sqlx::query(
            "SELECT seq, previous_block_seq, applied_start, input_end - input_start AS removed, inserted_units,
                    coalesce(block_operation::jsonb->>'action'='restoreParagraph',false) AS restored
             FROM docs_changes WHERE document_id=$1 AND block_id=$2 AND seq>$3
               AND (block_operation IS NULL OR block_operation::jsonb->>'action' NOT IN ('wiki','database','createPage','createDatabase','createRow','duplicatePage','renamePage','movePage','setPageState','setPageStyle'))
             ORDER BY seq LIMIT $4"
        )
        .bind(id)
        .bind(change.block_id)
        .bind(change.base_seq)
        .bind(MAX_HISTORY as i64 + 1)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_error)?;
        if rows.len() > MAX_HISTORY {
            return Err(resync());
        }
        let mut previous = None;
        let mut overlap = false;
        for row in rows {
            // 전체 교체 또는 중간 이력이 사라진 경우에는 위치를 추정하지 않는다.
            let parent = row
                .get::<Option<i64>, _>("previous_block_seq")
                .ok_or_else(resync)?;
            if previous.map_or(parent > change.base_seq, |seq| seq != parent) {
                return Err(resync());
            }
            // 복원 이전의 경계 삽입도 복원된 문장에 자동으로 붙이지 않는다.
            overlap |= row.get::<bool, _>("restored");
            let start: i32 = row.get("applied_start");
            if !overlap
                && range
                    .rebase(
                        TextRange {
                            start,
                            end: start + row.get::<i32, _>("removed"),
                        },
                        row.get("inserted_units"),
                    )
                    .is_err()
            {
                // 겹침을 찾은 뒤에도 최신 순번까지 이력이 이어지는지 확인한다.
                overlap = true;
            }
            previous = Some(row.get::<i64, _>("seq"));
        }
        if previous != Some(last_seq) {
            return Err(resync());
        }
        Ok((!overlap).then_some(range))
    }

    // 세션 갱신 시에도 유지되는 기기별 세션 ID를 검사한다. 구독은 활동 시각을 연장하지 않는다.
    async fn authorize(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        access: DocumentAccess,
        write: bool,
    ) -> Result<(Uuid, DocumentHead), DomainError> {
        let (file, owner, seq) = self.lock_document(tx, access, write).await?;
        Self::authorize_locked(tx, access, write, file, owner, seq).await
    }

    // API는 세션을, 예약 워커는 등록자의 현재 계정을 검증하고 문서와 파일을 잠근 뒤 사용한다.
    async fn authorize_locked(
        tx: &mut Transaction<'_, Postgres>,
        access: DocumentAccess,
        write: bool,
        file: Uuid,
        owner: Uuid,
        seq: i64,
    ) -> Result<(Uuid, DocumentHead), DomainError> {
        let (_, mut head) = Self::grant(tx, access, write, file, owner, seq).await?;
        head.rows = rows::load(tx, access, head.rows.seq).await?;
        // 상대편 열 또는 원본이 감춰진 경우 이쪽 열 순서·이름 충돌로도 추측하지 못하게 한다.
        // 이전 스키마에서는 관계 속성이 없으므로 새 필드는 JSON에서만 참조한다.
        if !head.limited_sources.is_empty() || !head.rows.hidden.is_empty() {
            let affected: Vec<Uuid> = sqlx::query_scalar(
                "SELECT DISTINCT p.source_id FROM docs_properties p
                 JOIN docs_databases t ON t.document_id=p.document_id AND t.id=(to_jsonb(p)->>'target_id')::uuid
                 WHERE p.document_id=$1 AND p.kind='relation' AND (t.page_id=ANY($2) OR EXISTS(
                    SELECT 1 FROM docs_column_limits c WHERE c.document_id=p.document_id AND c.member_id=$3
                    AND c.source_id=t.id AND c.property_id=(to_jsonb(p)->>'inverse_id')::uuid))"
            ).bind(access.document_id).bind(&head.rows.hidden).bind(access.member_id)
                .fetch_all(&mut **tx).await.map_err(db_error)?;
            head.limited_sources.extend(affected);
        }
        if let Some(page) = access.page_id {
            if head.rows.hidden.contains(&page) {
                return Err(unavailable());
            }
            if write && head.rows.read_only.contains(&page) {
                return Err(rows::forbidden());
            }
        }
        Ok((file, head))
    }

    // 문서 열람권은 별도로 판정한다. 응답 경로는 게시된 질문에만 접근한다.
    async fn lock_document(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        access: DocumentAccess,
        write: bool,
    ) -> Result<(Uuid, Uuid, i64), DomainError> {
        let lock = if write {
            "FOR UPDATE OF d, i"
        } else {
            "FOR SHARE OF d, i"
        };
        let row = sqlx::query(&format!(
            "SELECT d.file_id, d.head_seq, i.owner_id, s.login_started_at, s.last_activity_at
             FROM docs_documents d
             JOIN drive_items i ON i.id = d.file_id
             JOIN members owner ON owner.id = i.owner_id
             JOIN sessions s ON s.id = $2 AND s.member_id = $3
             JOIN members m ON m.id = s.member_id
             JOIN services svc ON svc.slug = 'naru-docs' AND svc.kind = 'native'
             WHERE d.id = $1 AND d.schema_version = 1 AND svc.visible
                AND ($4::uuid IS NULL OR EXISTS (SELECT 1 FROM docs_pages WHERE document_id=d.id AND id=$4))
                AND m.withdrawn_at IS NULL AND NOT m.suspended AND owner.withdrawn_at IS NULL AND NOT owner.suspended
                AND i.trashed_at IS NULL AND i.kind = 'file'
             {lock} FOR SHARE OF s, m, owner, svc"
        ))
        .bind(access.document_id)
        .bind(access.session_id)
        .bind(access.member_id)
        .bind(access.page_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_error)?
        .ok_or_else(unavailable)?;
        let file_id: Uuid = row.get("file_id");
        if is_session_expired(
            row.get("login_started_at"),
            row.get("last_activity_at"),
            self.clock.now(),
        ) || !PgSharingRepository::is_item_active_chain_tx(tx, file_id).await?
        {
            return Err(unavailable());
        }
        Ok((file_id, row.get("owner_id"), row.get("head_seq")))
    }

    // 실시간 순번만 확인할 때에는 매초 하위 페이지 전체를 탐색하지 않는다.
    async fn authorize_document(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        access: DocumentAccess,
        write: bool,
    ) -> Result<(Uuid, DocumentHead), DomainError> {
        let (file_id, owner, head_seq) = self.lock_document(tx, access, write).await?;
        Self::grant(tx, access, write, file_id, owner, head_seq).await
    }

    async fn grant(
        tx: &mut Transaction<'_, Postgres>,
        access: DocumentAccess,
        write: bool,
        file_id: Uuid,
        owner: Uuid,
        head_seq: i64,
    ) -> Result<(Uuid, DocumentHead), DomainError> {
        let is_owner = owner == access.member_id;
        let (can_edit, limited_sources, column_seq, row_seq, comment, suggestion) = if is_owner {
            (true, Vec::new(), 0, 0, false, false)
        } else {
            // 드라이브 허가가 있어야만 회원별 제한을 적용한다. 제한은 공유 권한을 부여하지 않는다.
            // 이행 전 공유에는 추가 권한이 없다.
            sqlx::query_as::<_,(bool, Vec<Uuid>, i64,i64,bool,bool)>(
                "SELECT s.role='edit', c.sources, c.changed_seq,
                  (SELECT COALESCE(max(changed_seq),0) FROM docs_row_limits
                   WHERE document_id=$3 AND member_id=s.grantee_member_id),
                  COALESCE((to_jsonb(s)->>'comment_allowed')::bool,false),
                  COALESCE((to_jsonb(s)->>'suggestion_allowed')::bool,false)
                 FROM member_file_shares s
                 CROSS JOIN LATERAL (
                     SELECT COALESCE(array_agg(DISTINCT source_id),'{}') AS sources,
                            COALESCE(max(changed_seq),0) AS changed_seq
                     FROM docs_column_limits WHERE document_id=$3 AND member_id=s.grantee_member_id
                 ) c
                 WHERE s.file_id=$1 AND s.grantee_member_id=$2 AND (s.role='edit' OR s.download_allowed)
                 FOR SHARE OF s"
            ).bind(file_id).bind(access.member_id).bind(access.document_id)
                .fetch_optional(&mut **tx).await.map_err(db_error)?.ok_or_else(unavailable)?
        };
        if write && !can_edit {
            return Err(DomainError::Forbidden {
                code: "EDIT_FORBIDDEN",
                message: "편집 권한이 필요합니다.".into(),
            });
        }
        Ok((
            file_id,
            DocumentHead {
                review: naru_core::domain::sharing::ReviewAccess {
                    comment,
                    suggestion,
                },
                hidden_calculations: Vec::new(),
                rows: naru_core::application::docs::RowLimits {
                    seq: row_seq,
                    ..Default::default()
                },
                limited_sources,
                column_seq,
                is_owner,
                head_seq,
                can_edit,
            },
        ))
    }
}

#[async_trait]
impl DocsRepository for PgDocsRepository {
    async fn suggestions(&self, access: DocumentAccess) -> Result<suggestions::Page, DomainError> {
        self.page_suggestions(access).await
    }
    async fn change_suggestion(
        &self,
        access: DocumentAccess,
        id: Uuid,
        action: suggestions::Action,
    ) -> Result<(), DomainError> {
        self.apply_suggestion(access, id, action).await
    }
    async fn editor_mention(
        &self,
        a: DocumentAccess,
        property: Option<Uuid>,
        thread: Option<Uuid>,
    ) -> Result<String, DomainError> {
        self.preview_editors(a, property, thread).await
    }
    async fn comment_choices(
        &self,
        a: DocumentAccess,
        property: Option<Uuid>,
        thread: Option<Uuid>,
        name: &str,
    ) -> Result<Vec<naru_core::application::docs::AssigneeChoice>, DomainError> {
        self.find_comment_members(a, property, thread, name).await
    }

    async fn threads(
        &self,
        access: DocumentAccess,
        change: Option<(Uuid, threads::Action)>,
    ) -> Result<threads::ThreadPage, DomainError> {
        self.page_threads(access, change).await
    }
    async fn applicant_request(
        &self,
        access: DocumentAccess,
        action: ApplicantAction,
    ) -> Result<Option<RequestStatus>, DomainError> {
        self.do_applicant_request(access, action).await
    }
    async fn pending_requests(
        &self,
        access: DocumentAccess,
    ) -> Result<Vec<PendingRequest>, DomainError> {
        self.do_pending_requests(access).await
    }
    async fn decide_request(
        &self,
        access: DocumentAccess,
        request: Uuid,
        kind: Permission,
        approve: bool,
        download_allowed: bool,
    ) -> Result<(), DomainError> {
        self.do_decide_request(access, request, kind, approve, download_allowed)
            .await
    }
    async fn change_form_link(
        &self,
        access: DocumentAccess,
        source: Uuid,
        change: form::LinkChange,
    ) -> Result<form::LinkState, DomainError> {
        self.edit_link(access, source, change).await
    }
    async fn member_view(
        &self,
        session: &SessionRecord,
        document_id: Uuid,
        mode: reading::ViewMode,
        check: bool,
    ) -> Result<reading::MemberView, DomainError> {
        public_reading::member_view(self, session, document_id, mode, check).await
    }
    async fn reading_preview(
        &self,
        access: DocumentAccess,
    ) -> Result<reading::Preview, DomainError> {
        public_reading::preview(self, access).await
    }

    async fn manage_reading(
        &self,
        access: DocumentAccess,
        change: reading::Change,
    ) -> Result<form::LinkState, DomainError> {
        public_reading::manage(self, access, change).await
    }

    async fn public_reading(&self, digest: [u8; 32]) -> Result<reading::Text, DomainError> {
        public_reading::read(self, digest).await
    }

    async fn public_form(&self, digest: [u8; 32]) -> Result<form::Form, DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let current = self.published_link(&mut tx, digest, false).await?;
        tx.commit().await.map_err(db_error)?;
        Ok(current.prompts())
    }
    async fn submit_public_form(
        &self,
        digest: [u8; 32],
        submission: form::Submission,
    ) -> Result<form::SubmissionResult, DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let current = self.published_link(&mut tx, digest, true).await?;
        let outcome = current.accept(&mut tx, submission).await?;
        tx.commit().await.map_err(db_error)?;
        Ok(outcome)
    }
    async fn manage_form(
        &self,
        access: DocumentAccess,
        source: Uuid,
        update: Option<form::Configure>,
    ) -> Result<Option<form::Settings>, DomainError> {
        self.configure(access, source, update).await
    }
    async fn read_form(
        &self,
        session: &SessionRecord,
        publication: Uuid,
    ) -> Result<form::Form, DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let current = self.published(&mut tx, session, publication, false).await?;
        tx.commit().await.map_err(db_error)?;
        Ok(current.prompts())
    }
    async fn submit_form(
        &self,
        session: &SessionRecord,
        publication: Uuid,
        submission: form::Submission,
    ) -> Result<(), DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let current = self.published(&mut tx, session, publication, true).await?;
        current.accept(&mut tx, submission).await?;
        tx.commit().await.map_err(db_error)
    }
    async fn upload(
        &self,
        access: DocumentAccess,
        upload: FileUpload,
    ) -> Result<BlockApproval, DomainError> {
        self.upload_attachment(access, upload).await
    }
    async fn preview_pdf(
        &self,
        access: DocumentAccess,
        attachment: Uuid,
        page: i32,
    ) -> Result<PdfPage, DomainError> {
        let result = crate::storage::preview::pdf_bytes(
            async {
                let (_, bytes) = self
                    .download_attachment(access, attachment, Some(attachments::Preview::Pdf))
                    .await?;
                Ok(bytes)
            },
            page,
        )
        .await?;
        // 변환하는 사이에 공유가 회수되거나 마지막 참조가 삭제될 수 있다.
        self.attachment_metadata(access, attachment, Some(attachments::Preview::Pdf))
            .await?;
        Ok(result)
    }
    async fn preview_image(
        &self,
        access: DocumentAccess,
        attachment: Uuid,
    ) -> Result<Vec<u8>, DomainError> {
        crate::storage::preview::image_bytes(async {
            let (_, bytes) = self
                .download_attachment(access, attachment, Some(attachments::Preview::Image))
                .await?;
            Ok(bytes)
        })
        .await
    }
    async fn download(
        &self,
        access: DocumentAccess,
        attachment: Uuid,
        cell: Option<FileCell>,
    ) -> Result<(String, Vec<u8>), DomainError> {
        self.download_attachment(access, attachment, cell.map(attachments::Preview::Cell))
            .await
    }
    async fn search(
        &self,
        session: &SessionRecord,
        search: SearchRequest,
    ) -> Result<Vec<SearchHit>, DomainError> {
        search::search(self, session, search).await
    }

    async fn home(&self, session: &SessionRecord) -> Result<DocsHome, DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        self.authorize_member(&mut tx, session).await?;
        let result = home::load(&mut tx, session.member_id).await?;
        tx.commit().await.map_err(db_error)?;
        Ok(result)
    }

    async fn reminder(
        &self,
        access: DocumentAccess,
        change: Option<reminders::Change>,
    ) -> Result<reminders::Reminder, DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let (file, owner, seq) = self
            .lock_document(&mut tx, access, change.is_some())
            .await?;
        let (_, head) = Self::authorize_locked(&mut tx, access, false, file, owner, seq).await?;
        thread_store::review_active(&mut tx, access, &head).await?;
        let state = reminder_store::configure(&mut tx, access, change).await?;
        tx.commit().await.map_err(db_error)?;
        Ok(state)
    }

    async fn subscription(
        &self,
        access: DocumentAccess,
        change: Option<Subscription>,
    ) -> Result<Subscription, DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let (file, owner, seq) = self
            .lock_document(&mut tx, access, change.is_some())
            .await?;
        let (_, head) = Self::authorize_locked(&mut tx, access, false, file, owner, seq).await?;
        // 댓글을 읽을 수 있으면 잠긴 페이지나 읽기 전용 행도 구독할 수 있다.
        thread_store::review_active(&mut tx, access, &head).await?;
        let state = subscriptions::configure(&mut tx, access, change).await?;
        tx.commit().await.map_err(db_error)?;
        Ok(state)
    }

    async fn readership(&self, access: DocumentAccess) -> Result<Readership, DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let (file, head) = self.authorize_document(&mut tx, access, false).await?;
        if !head.is_owner {
            return Err(unavailable());
        }
        // 공유는 파일·회원별 한 건, 최근 열기는 문서·회원별 한 건이다.
        // 행·열 제한은 문서 자체의 열람권을 부여하거나 없애지 않는다.
        let counts = sqlx::query(
            "SELECT count(*) AS eligible,
                    count(*) FILTER (WHERE v.opened_at >= $4::timestamptz - interval '24 hours') AS day,
                    count(*) FILTER (WHERE v.opened_at >= $4::timestamptz - interval '168 hours') AS week,
                    count(*) FILTER (WHERE v.opened_at >= $4::timestamptz - interval '720 hours') AS month
             FROM member_file_shares s
             JOIN members m ON m.id=s.grantee_member_id
             LEFT JOIN docs_visits v ON v.document_id=$2 AND v.member_id=m.id
                AND v.opened_at>=s.created_at AND v.opened_at<=$4::timestamptz
             WHERE s.file_id=$1 AND m.id<>$3 AND NOT m.suspended AND m.withdrawn_at IS NULL
               AND (s.role='edit' OR s.download_allowed)",
        )
        .bind(file)
        .bind(access.document_id)
        .bind(access.member_id)
        .bind(self.clock.now())
        .fetch_one(&mut *tx)
        .await
        .map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(Readership {
            eligible: counts.get("eligible"),
            last_24_hours: counts.get("day"),
            last_7_days: counts.get("week"),
            last_30_days: counts.get("month"),
        })
    }

    async fn versions(&self, access: DocumentAccess) -> Result<VersionHistory, DomainError> {
        self.version_history(access).await
    }

    async fn review_version(
        &self,
        access: DocumentAccess,
        revision: Uuid,
    ) -> Result<VersionReview, DomainError> {
        self.check_version(access, revision).await
    }
    async fn restore_version(
        &self,
        access: DocumentAccess,
        revision: Uuid,
        request: RestoreParagraph,
    ) -> Result<i64, DomainError> {
        self.apply_version(access, revision, request).await
    }
    async fn review_paragraph(
        &self,
        access: DocumentAccess,
        revision: Uuid,
        block: Uuid,
    ) -> Result<ParagraphReview, DomainError> {
        self.check_paragraph(access, revision, block).await
    }
    async fn restore_paragraph(
        &self,
        access: DocumentAccess,
        revision: Uuid,
        block: Uuid,
        request: RestoreParagraph,
    ) -> Result<i64, DomainError> {
        self.restore_text(access, revision, block, request).await
    }
    async fn preview_version(
        &self,
        access: DocumentAccess,
        revision: Uuid,
    ) -> Result<VersionPreview, DomainError> {
        self.version_preview(access, revision).await
    }

    async fn outline(
        &self,
        access: DocumentAccess,
        check: bool,
    ) -> Result<DocumentOutline, DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let (file_id, head) = self.authorize_document(&mut tx, access, false).await?;
        // 공유받은 사람에게는 소유자의 폴더 경로를 주지 않는다.
        let (folder_id, structure_seq): (Option<Uuid>, i64) = sqlx::query_as(
            "SELECT CASE WHEN $2 THEN i.parent_id END, d.structure_seq
             FROM docs_documents d JOIN drive_items i ON i.id=d.file_id WHERE d.id=$1",
        )
        .bind(access.document_id)
        .bind(head.is_owner)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_error)?;
        // 표시 직전과 표시 중에는 본문이나 페이지 목록을 다시 읽지 않고 권한과 순번을 확인한다.
        let revision = hex::encode(
            Sha256::new()
                .chain_update(access.session_id)
                .chain_update(access.document_id)
                .chain_update(structure_seq.to_be_bytes())
                .chain_update(head.column_seq.to_be_bytes())
                .chain_update(head.rows.seq.to_be_bytes())
                .finalize(),
        );
        let pages = if check {
            Vec::new()
        } else {
            let limits = rows::load(&mut tx, access, head.rows.seq).await?;
            pages::outline(&mut tx, access.document_id, &limits.hidden).await?
        };
        tx.commit().await.map_err(db_error)?;
        Ok(DocumentOutline {
            file_id,
            folder_id,
            revision,
            pages,
        })
    }

    async fn notices(
        &self,
        access: DocumentAccess,
        offset: u32,
    ) -> Result<naru_core::application::docs::NoticePage, DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let (_, mut head) = self.authorize(&mut tx, access, false).await?;
        let items = notifications::list(&mut tx, access, &mut head, offset).await?;
        tx.commit().await.map_err(db_error)?;
        Ok(items)
    }

    async fn read_notice(
        &self,
        access: DocumentAccess,
        notice: Uuid,
    ) -> Result<NoticeTarget, DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let (_, mut head) = self.authorize(&mut tx, access, false).await?;
        let page = notifications::read(&mut tx, access, &mut head, notice).await?;
        tx.commit().await.map_err(db_error)?;
        Ok(page)
    }

    async fn favorite(&self, access: DocumentAccess, favorite: bool) -> Result<(), DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        self.authorize_document(&mut tx, access, false).await?;
        sqlx::query("UPDATE docs_visits SET favorite=$3 WHERE member_id=$1 AND document_id=$2 RETURNING document_id")
            .bind(access.member_id).bind(access.document_id).bind(favorite)
            .fetch_optional(&mut *tx).await.map_err(db_error)?.ok_or_else(unavailable)?;
        tx.commit().await.map_err(db_error)
    }

    async fn start(
        &self,
        session: &SessionRecord,
        folder: Option<Uuid>,
        copy_id: Option<Uuid>,
        language: Language,
    ) -> Result<Uuid, DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        self.authorize_member(&mut tx, session).await?;
        let owner = session.member_id;
        if !home::claim(&mut tx, owner, copy_id).await? {
            let doc=sqlx::query_scalar::<_,Option<Uuid>>("SELECT document_id FROM docs_starts WHERE member_id=$1 AND copy_id IS NOT DISTINCT FROM $2")
                .bind(owner).bind(copy_id).fetch_one(&mut *tx).await.map_err(db_error)?
                .ok_or_else(||DomainError::Conflict{code:"DOCS_ALREADY_STARTED",message:"이미 나루닥스를 이용했습니다.".into()})?;
            self.authorize_document(
                &mut tx,
                DocumentAccess {
                    session_id: session.id,
                    member_id: owner,
                    document_id: doc,
                    page_id: None,
                },
                false,
            )
            .await?;
            tx.commit().await.map_err(db_error)?;
            return Ok(doc);
        }
        // 일반 생성과 도움말 사본도 최초 기록을 먼저 확보하여 폴더 잠금 순서를 통일한다.
        if copy_id.is_some() {
            home::claim(&mut tx, owner, None).await?;
        }
        let guide = templates::guide(language);
        let doc = home::insert(&mut tx, owner, folder, guide.title, &guide.blocks).await?;
        let access = DocumentAccess {
            session_id: session.id,
            member_id: owner,
            document_id: doc,
            page_id: None,
        };
        let (_, head) = self.authorize_document(&mut tx, access, true).await?;
        guide::populate(&mut tx, access, &head, guide).await?;
        sqlx::query("UPDATE docs_starts SET document_id=$3 WHERE member_id=$1 AND copy_id IS NOT DISTINCT FROM $2")
            .bind(owner).bind(copy_id).bind(doc).execute(&mut *tx).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(doc)
    }

    async fn templates(
        &self,
        session: &SessionRecord,
    ) -> Result<Vec<templates::Template>, DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        self.authorize_member(&mut tx, session).await?;
        tx.commit().await.map_err(db_error)?;
        Ok(templates::catalog().collect())
    }

    async fn storage(&self, session: &SessionRecord) -> Result<Option<StorageFolder>, DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        self.authorize_member(&mut tx, session).await?;
        let id = sqlx::query_scalar(
            "SELECT folder_item_id FROM docs_storage_folders WHERE member_id=$1",
        )
        .bind(session.member_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?;
        let folder = if let Some(id) = id {
            Self::active_folder(&mut tx, session.member_id, id).await?
        } else {
            None
        };
        tx.commit().await.map_err(db_error)?;
        Ok(folder)
    }

    async fn set_storage(
        &self,
        session: &SessionRecord,
        folder: Option<Uuid>,
    ) -> Result<StorageFolder, DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        self.authorize_member(&mut tx, session).await?;
        let folder = Self::select_folder(&mut tx, session.member_id, folder).await?;
        tx.commit().await.map_err(db_error)?;
        Ok(folder)
    }

    async fn create(
        &self,
        session: &SessionRecord,
        folder: Option<Uuid>,
        title: &str,
        template_id: Option<&str>,
    ) -> Result<Uuid, DomainError> {
        let title = validate_entry_name(title)?;
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        self.authorize_member(&mut tx, session).await?;
        let blocks = templates::initial_blocks(template_id)?;
        let owner = session.member_id;
        if home::installed(&mut tx).await? {
            home::claim(&mut tx, owner, None).await?;
        }
        let doc = home::insert(&mut tx, owner, folder, &title, &blocks).await?;
        tx.commit().await.map_err(db_error)?;
        Ok(doc)
    }

    async fn rename(
        &self,
        access: DocumentAccess,
        old: &str,
        title: &str,
    ) -> Result<String, DomainError> {
        let title = validate_entry_name(title)?;
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let (file, _) = self.authorize(&mut tx, access, true).await?;
        let result = sqlx::query(
            "UPDATE drive_items SET name=$1,updated_at=now() WHERE id=$2 AND owner_id=$3 AND name=$4"
        )
            .bind(&title).bind(file).bind(access.member_id).bind(old).execute(&mut *tx).await.map_err(entry_error)?;
        if result.rows_affected() != 1 {
            let owner: Uuid = sqlx::query_scalar("SELECT owner_id FROM drive_items WHERE id=$1")
                .bind(file)
                .fetch_one(&mut *tx)
                .await
                .map_err(db_error)?;
            if owner != access.member_id {
                return Err(DomainError::Forbidden {
                    code: "OWNER_ONLY",
                    message: "소유자만 제목을 변경할 수 있습니다.".into(),
                });
            }
            return Err(resync());
        }
        tx.commit().await.map_err(db_error)?;
        Ok(title)
    }

    async fn mention_targets(
        &self,
        access: DocumentAccess,
        query: &str,
    ) -> Result<Vec<MentionTarget>, DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let (_, head) = self.authorize(&mut tx, access, false).await?;
        if !head.can_edit {
            return Err(DomainError::Forbidden {
                code: "EDIT_FORBIDDEN",
                message: "편집 권한이 필요합니다.".into(),
            });
        }
        let targets = mentions::targets(&mut tx, access, query, None).await?;
        tx.commit().await.map_err(db_error)?;
        Ok(targets)
    }

    async fn assignees(
        &self,
        access: DocumentAccess,
        row: Uuid,
        property: Uuid,
        name: Option<&str>,
    ) -> Result<Vec<naru_core::application::docs::AssigneeChoice>, DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let (_, head) = self.authorize(&mut tx, access, true).await?;
        let candidates =
            properties::assignees::search(&mut tx, access, &head, row, property, name).await?;
        tx.commit().await.map_err(db_error)?;
        Ok(candidates)
    }

    async fn access_members(
        &self,
        access: DocumentAccess,
        source: Uuid,
        rows: bool,
    ) -> Result<Vec<naru_core::application::docs::ColumnMember>, DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let (file, head) = self.authorize(&mut tx, access, false).await?;
        if !head.is_owner {
            return Err(pages::structure_forbidden());
        }
        let members = columns::members(&mut tx, access, file, source, rows).await?;
        tx.commit().await.map_err(db_error)?;
        Ok(members)
    }

    async fn live_head(
        &self,
        access: DocumentAccess,
        peers: &[LivePeer],
    ) -> Result<(DocumentHead, Vec<LiveMember>), DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        // 행이 숨겨지거나 페이지가 사라져도 기존 문서 순번을 보내 편집기가 권한 변화를 처리하게 한다.
        let (file, head) = self
            .authorize_document(
                &mut tx,
                DocumentAccess {
                    page_id: None,
                    ..access
                },
                false,
            )
            .await?;
        let members = if peers.is_empty() {
            Vec::new()
        } else {
            presence::members(
                &mut tx,
                access,
                file,
                peers,
                head.head_seq,
                self.clock.as_ref(),
            )
            .await?
        };
        tx.commit().await.map_err(db_error)?;
        Ok((head, members))
    }

    async fn snapshot(
        &self,
        access: DocumentAccess,
        after: Option<i64>,
    ) -> Result<DocumentSnapshot, DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let (file_id, mut head) = self.authorize(&mut tx, access, false).await?;
        if !head.is_owner {
            properties::calculations::restrictions(&mut tx, access, &mut head).await?;
        }
        if after.is_some_and(|seq| !(0..=head.head_seq).contains(&seq)) {
            return Err(resync());
        }
        let (title, structure_seq, has_styles) = sqlx::query_as::<_, (String,i64,bool)>(
            "SELECT i.name,d.structure_seq,to_regclass('docs_page_styles') IS NOT NULL FROM drive_items i JOIN docs_documents d ON i.id=d.file_id WHERE i.id=$1",
        )
        .bind(file_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_error)?;
        let all = pages::list(
            &mut tx,
            access.document_id,
            &head.limited_sources,
            &head.rows,
        )
        .await?;
        let page_state = all
            .iter()
            .find(|p| Some(p.id) == access.page_id)
            .map(|p| p.effective)
            .unwrap_or_default();
        let mut pages = Vec::new();
        let mut inactive_pages = Vec::new();
        // 복원 목록은 편집자가 루트를 열 때만 제공한다. 숨겨진 자손을 따로 노출하지 않는다.
        let mut active = std::collections::HashSet::new();
        for page in all {
            if page.effective.inactive() {
                if head.can_edit
                    && (head.is_owner || !page.protected_branch)
                    && access.page_id.is_none()
                    && page.parent_id.is_none_or(|id| active.contains(&id))
                {
                    inactive_pages.push(page);
                }
            } else {
                if page.effective == naru_core::application::docs::PageState::Active {
                    active.insert(page.id);
                }
                pages.push(page);
            }
        }
        // 제한된 행을 제외한 표시 순서만 보낸다. 실제 순서는 복원 ZIP과 저장소에 유지한다.
        if !head.rows.hidden.is_empty() {
            let mut positions = std::collections::HashMap::new();
            for page in pages.iter_mut().chain(&mut inactive_pages) {
                if page.row_id.is_some() {
                    let next = positions.entry(page.parent_id).or_insert(0);
                    page.position = *next;
                    *next += 1;
                }
            }
        }
        if !page_state.inactive() {
            properties::load(
                &mut tx,
                access.document_id,
                &mut pages,
                properties::Scope::Page(access.page_id, access.member_id, &head),
            )
            .await?;
        }
        let page_style = if has_styles && !page_state.inactive() {
            page_styles::load(&mut tx, access).await?
        } else {
            None
        };
        let wiki = if page_state.inactive() {
            None
        } else {
            wiki::load(&mut tx, access, &head, &pages, page_state).await?
        };
        let full_snapshot = after.is_none_or(|seq| seq < structure_seq)
            || sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT FROM docs_blocks WHERE document_id=$1 AND page_id IS NOT DISTINCT FROM $2 AND kind='synced')")
            .bind(access.document_id).bind(access.page_id).fetch_one(&mut *tx).await.map_err(db_error)?;
        let mut blocks:Vec<_> = sqlx::query(
            "SELECT b.id, parent_id, kind, language, checked, marks, cells, body, last_seq, b.image, b.media,
              CASE WHEN a.id IS NOT NULL THEN jsonb_build_object('pdf',a.pdf,'id',a.id,'name',a.name,'size',a.size_bytes,'mime',a.mime,'sha256',a.sha256) END AS attachment
            FROM docs_blocks b LEFT JOIN docs_attachments a ON a.document_id=b.document_id AND a.id=b.attachment_id
            WHERE b.document_id = $1 AND last_seq > $2 AND b.page_id IS NOT DISTINCT FROM $3 AND NOT $4 ORDER BY position",
        )
        .bind(access.document_id)
        .bind(if full_snapshot{-1}else{after.unwrap_or(-1)}).bind(access.page_id).bind(page_state.inactive())
        .fetch_all(&mut *tx)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|r| Paragraph {
            synced:None,
            media:r.get::<Option<Json<Media>>,_>("media").map(|j|j.0),
            image:r.get::<Option<Json<ImageDescription>>,_>("image").map(|j|j.0),
            attachment:r.get::<Option<Json<Attachment>>,_>("attachment").map(|j|j.0),
            marks:r.get::<Json<Vec<InlineMark>>,_>("marks").0, parent_id:r.get("parent_id"),
            kind:r.get("kind"),language:r.get("language"),checked:r.get("checked"),cells:r.get::<Option<Json<TableCells>>,_>("cells").map(|j|j.0),
            id: r.get("id"),
            text: r.get("body"),
            last_seq: r.get("last_seq"),
        })
        .collect();
        synced::resolve(&mut tx, access.document_id, &mut blocks, &pages, &head).await?;
        let (undo, redo) = if head.can_edit
            && !access
                .page_id
                .is_some_and(|id| head.rows.read_only.contains(&id))
            && page_state == naru_core::application::docs::PageState::Active
        {
            history::targets(&mut tx, access).await?
        } else {
            (None, None)
        };
        if after.is_none() && home::installed(&mut tx).await? {
            home::claim(&mut tx, access.member_id, None).await?;
            sqlx::query(
                "INSERT INTO docs_visits(member_id,document_id) VALUES($1,$2)
                ON CONFLICT(member_id,document_id) DO UPDATE SET opened_at=clock_timestamp()",
            )
            .bind(access.member_id)
            .bind(access.document_id)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        }
        tx.commit().await.map_err(db_error)?;
        Ok(DocumentSnapshot {
            page_style,
            wiki,
            page_state,
            inactive_pages,
            pages,
            undo,
            redo,
            full_snapshot,
            title,
            head,
            file_id,
            blocks,
        })
    }

    async fn edit_block(
        &self,
        access: DocumentAccess,
        change: BlockChange,
    ) -> Result<BlockApproval, DomainError> {
        self.apply_structure(access, change).await
    }

    async fn conflict_copy(
        &self,
        access: DocumentAccess,
        change: ParagraphChange,
        base_text: String,
        draft: Option<String>,
    ) -> Result<(Uuid, String), DomainError> {
        conflicts::save(self, access, change, base_text, draft).await
    }

    async fn apply(
        &self,
        access: DocumentAccess,
        change: ParagraphChange,
    ) -> Result<i64, DomainError> {
        change.validate()?;
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let (file, head) = self.authorize(&mut tx, access, true).await?;
        let id = access.document_id;
        let digest = Sha256::digest(change.text.as_bytes()).to_vec();
        if let Some(row) = sqlx::query(
            "SELECT seq, page_id, block_id, base_seq, input_start, input_end,block_operation,
                    COALESCE(inserted_sha256,body_sha256) AS request_hash FROM docs_changes
             WHERE document_id = $1 AND actor_id = $2 AND change_id = $3",
        )
        .bind(id)
        .bind(access.member_id)
        .bind(change.change_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?
        {
            if row.get::<Option<Uuid>, _>("page_id") != access.page_id
                || row.get::<Option<String>, _>("block_operation").is_some()
                || row.get::<Uuid, _>("block_id") != change.block_id
                || row.get::<i64, _>("base_seq") != change.base_seq
                || row.get::<Option<i32>, _>("input_start") != change.range.map(|r| r.start)
                || row.get::<Option<i32>, _>("input_end") != change.range.map(|r| r.end)
                || row.get::<Vec<u8>, _>("request_hash") != digest
            {
                return Err(DomainError::Conflict {
                    code: "CHANGE_ID_REUSED",
                    message: "이미 다른 요청에 사용한 변경 ID입니다.".into(),
                });
            }
            tx.commit().await.map_err(db_error)?;
            return Ok(row.get("seq"));
        }
        let seq = Self::save_paragraph(&mut tx, access, file, head.head_seq, change, digest, None)
            .await?;
        tx.commit().await.map_err(db_error)?;
        seq.ok_or_else(resync)
    }
}

impl PgDocsRepository {
    // 직접 입력과 제안 수락 모두 같은 잠금 안에서 범위·서식·본문 이력을 기록한다.
    async fn save_paragraph(
        tx: &mut Transaction<'_, Postgres>,
        access: DocumentAccess,
        file: Uuid,
        head_seq: i64,
        change: ParagraphChange,
        digest: Vec<u8>,
        operation: Option<&str>,
    ) -> Result<Option<i64>, DomainError> {
        let id = access.document_id;
        pages::ensure_body_editable(tx, id, access.page_id).await?;
        if change.base_seq > head_seq {
            return Err(resync());
        }
        let block =
            sqlx::query("SELECT last_seq,body,kind,checked,marks,position,parent_id FROM docs_blocks WHERE document_id=$1 AND id=$2 AND page_id IS NOT DISTINCT FROM $3")
                .bind(id)
                .bind(change.block_id).bind(access.page_id)
                .fetch_optional(&mut **tx)
                .await
                .map_err(db_error)?
                .ok_or_else(resync)?;
        if block.get::<&str, _>("kind") == "synced" {
            return Err(synced::invalid());
        }
        if block.get::<&str, _>("kind") == "bookmark" {
            return Err(DomainError::Unprocessable {
                code: "BOOKMARK_TEXT",
                message: "북마크 편집에서 변경해 주세요.".into(),
            });
        }
        if block.get::<&str, _>("kind") == "attachment" {
            return Err(attachments::invalid());
        }
        if is_source(block.get("kind")) {
            if change.base_seq < head_seq {
                return Err(resync());
            }
            return Err(DomainError::Unprocessable {
                code: "SOURCE_TEXT",
                message: "원문 편집에서 변경해 주세요.".into(),
            });
        }
        if block.get::<String, _>("kind") == "table" {
            if change.base_seq < head_seq {
                return Err(resync());
            }
            return Err(DomainError::Unprocessable {
                code: "TABLE_TEXT",
                message: "일반 표는 표 편집에서 변경해 주세요.".into(),
            });
        }
        if matches!(
            block.get::<&str, _>("kind"),
            "columns" | "tabs" | "column" | "tab"
        ) {
            return Err(DomainError::Unprocessable {
                code: "LAYOUT_TEXT",
                message: "다단과 탭의 이름은 블록 메뉴에서 변경해 주세요.".into(),
            });
        }
        if block.get::<&str, _>("kind") == "toc" {
            if change.base_seq < head_seq {
                return Err(resync());
            }
            return Err(DomainError::Unprocessable {
                code: "TOC_TEXT",
                message: "목차에는 본문을 입력할 수 없습니다.".into(),
            });
        }
        if block.get::<String, _>("kind") == "divider" {
            if change.base_seq < head_seq {
                return Err(resync());
            }
            return Err(DomainError::Unprocessable {
                code: "DIVIDER_TEXT",
                message: "구분선에는 본문을 입력할 수 없습니다.".into(),
            });
        }
        let last_seq: i64 = block.get("last_seq");
        let original = block.get::<Json<Vec<InlineMark>>, _>("marks").0;
        let (body, applied_start, marks) = if change.range.is_some() {
            let Some(range) = Self::rebase(tx, id, &change, last_seq).await? else {
                if block.get::<&str, _>("kind") == "paragraph" {
                    conflicts::reject(tx, access, file, &change).await?;
                }
                // 거절 기록만 커밋하고 기존 409 응답을 유지한다.
                return Ok(None);
            };
            (
                range.splice(block.get("body"), &change.text)?,
                Some(range.start),
                inline::splice(
                    original.clone(),
                    range,
                    change.text.encode_utf16().count() as i32,
                ),
            )
        } else {
            if change.base_seq < last_seq {
                return Err(resync());
            }
            (change.text.clone(), None, Vec::new())
        };
        let seq: i64 = sqlx::query_scalar(
            "UPDATE docs_documents SET head_seq = head_seq + 1 WHERE id = $1 RETURNING head_seq",
        )
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_error)?;
        sqlx::query(
            "UPDATE docs_blocks SET body = $3, last_seq = $4, marks=$5 WHERE document_id = $1 AND id = $2",
        )
        .bind(id)
        .bind(change.block_id)
        .bind(&body)
        .bind(seq)
        .bind(Json(&marks))
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
        sqlx::query(
            "INSERT INTO docs_changes
             (document_id, seq, actor_id, change_id, block_id, base_seq, body, body_sha256,
              input_start, input_end, applied_start, inserted_units, inserted_sha256, previous_block_seq,page_id,block_operation)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16)"
        )
        .bind(id)
        .bind(seq)
        .bind(access.member_id)
        .bind(change.change_id)
        .bind(change.block_id)
        .bind(change.base_seq)
        .bind(&body)
        .bind(Sha256::digest(body.as_bytes()).to_vec())
        .bind(change.range.map(|r|r.start))
        .bind(change.range.map(|r|r.end))
        .bind(applied_start)
        .bind(change.range.map(|_|change.text.encode_utf16().count() as i32))
        .bind(change.range.map(|_|digest))
        .bind(change.range.map(|_|last_seq)).bind(access.page_id).bind(operation)
        .execute(&mut **tx).await.map_err(db_error)?;
        history::record(
            tx,
            access,
            seq,
            vec![history::State::text(
                change.block_id,
                &block,
                block.get("body"),
                original,
            )],
            vec![history::State::text(change.block_id, &block, body, marks)],
        )
        .await?;
        sqlx::query("UPDATE drive_items SET updated_at=now() WHERE id=$1")
            .bind(file)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?;
        Ok(Some(seq))
    }
}
