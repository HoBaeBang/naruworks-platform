//! 두 발행본을 검증하고 같은 위치의 독립 일반 문단 하나를 새 승인으로 기록한다.
use super::*;

fn unsupported() -> DomainError {
    DomainError::Unprocessable {
        code: "PARAGRAPH_UNAVAILABLE",
        message: "위치가 같은 독립 일반 문단만 복원할 수 있습니다.".into(),
    }
}

impl History {
    pub(super) fn pair(&self, revision: Uuid) -> Result<(&Stored, &Stored), DomainError> {
        let old = self.selected(revision)?.0;
        let current = self.selected(self.current.ok_or_else(resync)?)?.0;
        let info = &current.info;
        if self.versions.first() != Some(current)
            || info.number <= old.info.number
            || info.snapshot_seq != self.head_seq
            || info.thread_seq != self.thread_seq
            || info.title != self.title
            || old.info.snapshot_seq > info.snapshot_seq
            || old.info.thread_seq > info.thread_seq
        {
            return Err(resync());
        }
        Ok((old, current))
    }
}

struct Checked {
    review: ParagraphReview,
    slot: archive::Slot,
    last_seq: i64,
}

impl Checked {
    async fn validate(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        doc: Uuid,
        block: Uuid,
    ) -> Result<(), DomainError> {
        let page = self.slot.page;
        // 승인 순번과 별개로 페이지·블록의 실제 상태 및 변경으로 영향받는 연결을 확인한다.
        let valid: bool = sqlx::query_scalar(
            "SELECT EXISTS (
             SELECT FROM docs_blocks b WHERE b.document_id=$1 AND b.id=$2
             AND b.page_id IS NOT DISTINCT FROM $3 AND b.position=$4 AND b.body=$5 AND b.last_seq=$6
             AND b.kind='paragraph' AND b.parent_id IS NULL AND NOT b.checked
             AND b.marks='[]'::jsonb AND b.language IS NULL AND b.cells IS NULL
             AND b.attachment_id IS NULL AND b.image IS NULL AND b.media IS NULL
             AND ($3::uuid IS NULL OR EXISTS (
                SELECT FROM docs_pages p WHERE p.document_id=$1 AND p.id=$3
                AND p.position=$7 AND p.parent_id IS NULL AND p.state='active'
                AND NOT EXISTS (SELECT FROM docs_rows WHERE document_id=$1 AND page_id=$3)
                AND NOT EXISTS (SELECT FROM docs_databases WHERE document_id=$1 AND page_id=$3)))
             AND NOT EXISTS (SELECT FROM docs_blocks WHERE document_id=$1 AND
                 (parent_id=$2 OR CASE WHEN kind='synced' THEN body::uuid=b.id ELSE false END))
             AND NOT EXISTS (SELECT FROM docs_threads WHERE document_id=$1 AND anchor_block_id=$2)
             AND NOT EXISTS (SELECT FROM docs_suggestions WHERE document_id=$1 AND block_id=$2)
             AND NOT EXISTS (SELECT FROM docs_wiki_pages WHERE document_id=$1
                 AND page_id IS NOT DISTINCT FROM $3 AND expires_on IS NOT NULL))",
        )
        .bind(doc)
        .bind(block)
        .bind(page)
        .bind(self.slot.position)
        .bind(&self.review.current_text)
        .bind(self.last_seq)
        .bind(self.slot.page_position)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_error)?;
        if !valid {
            return Err(unsupported());
        }
        pages::ensure_body_editable(tx, doc, page).await
    }
}

impl PgDocsRepository {
    async fn compare_paragraph(
        &self,
        history: &History,
        access: DocumentAccess,
        revision: Uuid,
        block: Uuid,
    ) -> Result<Checked, DomainError> {
        let (old, current) = history.pair(revision)?;
        let before = self.read_version(old).await?;
        let (origin, prior_seq, previous) = before.paragraph(block).ok_or_else(unsupported)?;
        let latest = self.read_version(current).await?;
        let (slot, last_seq, text) = latest.paragraph(block).ok_or_else(unsupported)?;
        if origin != slot || prior_seq > last_seq || previous.trim().is_empty() {
            return Err(unsupported());
        }
        if previous == text {
            return Err(DomainError::Unprocessable {
                code: "PARAGRAPH_UNCHANGED",
                message: "현재 본문과 같습니다.".into(),
            });
        }
        // 실제로 검토한 두 파일과 세션·대상을 묶는다. 클라이언트가 보낸 본문은 받지 않는다.
        let review = hex::encode(Sha256::digest(format!(
            "{}:{}:{}:{}:{}:{}:{}:{}",
            access.session_id,
            access.document_id,
            block,
            revision,
            old.digest,
            current.info.id,
            current.digest,
            history.head_seq
        )));
        Ok(Checked {
            slot,
            last_seq,
            review: ParagraphReview {
                page_id: slot.page,
                position: slot.position,
                current: current.info.id,
                base_seq: history.head_seq,
                previous_text: previous.to_owned(),
                current_text: text.to_owned(),
                review,
            },
        })
    }

    pub(in super::super) async fn check_paragraph(
        &self,
        access: DocumentAccess,
        revision: Uuid,
        block: Uuid,
    ) -> Result<ParagraphReview, DomainError> {
        let history = self.retained(access).await?;
        let checked = self
            .compare_paragraph(&history, access, revision, block)
            .await?;
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let fresh = self.retained_tx(&mut tx, access, false).await?;
        if history.pair(revision)? != fresh.pair(revision)? {
            return Err(resync());
        }
        checked.validate(&mut tx, access.document_id, block).await?;
        tx.commit().await.map_err(db_error)?;
        Ok(checked.review)
    }

    pub(in super::super) async fn restore_text(
        &self,
        access: DocumentAccess,
        revision: Uuid,
        block: Uuid,
        request: RestoreParagraph,
    ) -> Result<i64, DomainError> {
        let operation = serde_json::json!({
            "action":"restoreParagraph",
            "revision":revision,
            "session":hex::encode(Sha256::digest(access.session_id.as_bytes())),
            "current":request.current,
            "review":request.review
        })
        .to_string();
        // 1차 조회 후 잠금을 풀고 ZIP 두 개를 읽는다. 그사이 같은 요청이 승인될 수도 있다.
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let history = self.retained_tx(&mut tx, access, false).await?;
        if let Some(seq) = replay(&mut tx, access, block, &request, &operation).await? {
            return Ok(seq);
        }
        tx.commit().await.map_err(db_error)?;
        if history.current != Some(request.current) || history.head_seq != request.base_seq {
            return Err(resync());
        }
        let checked = self
            .compare_paragraph(&history, access, revision, block)
            .await?;
        if checked.review.review != request.review {
            return Err(resync());
        }
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let fresh = self.retained_tx(&mut tx, access, true).await?;
        if let Some(seq) = replay(&mut tx, access, block, &request, &operation).await? {
            return Ok(seq);
        }
        if history.pair(revision)? != fresh.pair(revision)? {
            return Err(resync());
        }
        checked.validate(&mut tx, access.document_id, block).await?;
        let change = ParagraphChange {
            block_id: block,
            base_seq: request.base_seq,
            change_id: request.change_id,
            text: checked.review.previous_text,
            range: Some(TextRange {
                start: 0,
                end: checked.review.current_text.encode_utf16().count() as i32,
            }),
        };
        change.validate()?;
        let digest = Sha256::digest(change.text.as_bytes()).to_vec();
        let seq = Self::save_paragraph(
            &mut tx,
            DocumentAccess {
                page_id: checked.slot.page,
                ..access
            },
            fresh.pair(revision)?.1.file,
            fresh.head_seq,
            change,
            digest,
            Some(&operation),
        )
        .await?
        .ok_or_else(resync)?;
        tx.commit().await.map_err(db_error)?;
        Ok(seq)
    }
}

async fn replay(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    block: Uuid,
    request: &RestoreParagraph,
    operation: &str,
) -> Result<Option<i64>, DomainError> {
    let row = sqlx::query(
        "SELECT seq,block_id,base_seq,block_operation FROM docs_changes
             WHERE document_id=$1 AND actor_id=$2 AND change_id=$3",
    )
    .bind(access.document_id)
    .bind(access.member_id)
    .bind(request.change_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?;
    let Some(row) = row else { return Ok(None) };
    if row.get::<Uuid, _>("block_id") != block
        || row.get::<i64, _>("base_seq") != request.base_seq
        || row.get::<Option<String>, _>("block_operation").as_deref() != Some(operation)
    {
        return Err(DomainError::Conflict {
            code: "CHANGE_ID_REUSED",
            message: "이미 다른 요청에 사용한 변경 ID입니다.".into(),
        });
    }
    Ok(Some(row.get("seq")))
}
