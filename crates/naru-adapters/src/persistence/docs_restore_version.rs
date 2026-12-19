//! 일반 문서의 두 발행본 전체를 대조한다. 일부 블록만 골라 적용하지 않는다.
use super::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fmt::Write;

fn unsupported() -> DomainError {
    DomainError::Unprocessable {
        code: "RESTORE_UNSUPPORTED",
        message: "페이지 구조나 블록, 참조를 온전히 복원할 수 없습니다.".into(),
    }
}

// 미리보기는 표시할 수 없는 필드를 생략한다. 복원에서는 검증한 원문을 다시 읽고
// 현재 발행기가 기록하는 필수 필드 누락과 미지원 필드를 모두 거부한다.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Snapshot {
    schema_version: i32,
    document_id: Uuid,
    drive_file_id: Uuid,
    title: String,
    snapshot_seq: i64,
    thread_seq: i64,
    #[serde(default)]
    threads: Vec<Value>,
    #[serde(default)]
    pages: Vec<Page>,
    blocks: Vec<Block>,
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Page {
    id: Uuid,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    parent_id: Option<Uuid>,
    position: i32,
    state: String,
    title: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Block {
    id: Uuid,
    page_id: Option<Uuid>,
    position: i32,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    parent_id: Option<Uuid>,
    kind: String,
    checked: bool,
    marks: Vec<Value>,
    last_seq: i64,
    text: String,
}

impl Block {
    fn valid(&self) -> bool {
        !self.id.is_nil()
            && self.parent_id.is_none()
            && self.marks.is_empty()
            && self.text.len() <= 65536
            && !self.text.contains('\0')
            && (!self.checked || self.kind == "checklist")
            && matches!(
                self.kind.as_str(),
                "paragraph"
                    | "heading1"
                    | "heading2"
                    | "heading3"
                    | "heading4"
                    | "quote"
                    | "bullet"
                    | "numbered"
                    | "checklist"
                    | "toggle"
                    | "callout"
            )
    }
}

impl Snapshot {
    fn decode(_: archive::Text, bytes: Vec<u8>) -> Result<Self, DomainError> {
        let doc: Self = serde_json::from_slice(&bytes).map_err(|_| unsupported())?;
        if doc.schema_version != 1
            || doc.drive_file_id.is_nil()
            || doc.snapshot_seq < 0
            || validate_entry_name(&doc.title)? != doc.title
            || doc.blocks.len() > 2000
            || doc.pages.len() > 200
            || doc.threads.is_empty() != (doc.thread_seq == 0)
            || doc.threads.iter().any(|thread| {
                thread.get("anchor").is_some()
                    || thread
                        .get("comments")
                        .and_then(Value::as_array)
                        .is_none_or(Vec::is_empty)
            })
        {
            return Err(unsupported());
        }
        let mut positions = HashMap::new();
        let mut ranks = HashMap::from([(None, 0)]);
        for (index, page) in doc.pages.iter().enumerate() {
            let next = positions.entry(page.parent_id).or_insert(0);
            if page.id.is_nil()
                || page.id == doc.document_id
                || page.state != "active"
                || !ranks.contains_key(&page.parent_id)
                || page.position != *next
                || pages::title(&page.title)? != page.title
            {
                return Err(unsupported());
            }
            *next += 1;
            ranks.insert(Some(page.id), index + 1);
        }
        // ZIP 검증에서 ID 중복과 존재하지 않는 페이지 연결을 이미 거절했다.
        let mut counts = vec![0; ranks.len()];
        let mut last = 0;
        for block in &doc.blocks {
            let rank = ranks[&block.page_id];
            if !block.valid() || rank < last || block.position != counts[rank] {
                return Err(unsupported());
            }
            counts[rank] += 1;
            last = rank;
        }
        if counts.contains(&0) {
            return Err(unsupported());
        }
        Ok(doc)
    }

    fn display(&self) -> String {
        let mut text = format!("# {}", self.title);
        let mut pages = self.pages.iter();
        let mut page = None;
        for b in &self.blocks {
            if b.page_id != page {
                page = b.page_id;
                if let Some(p) = pages.next() {
                    let _ = write!(text, "\n\n▣ {}", p.title);
                }
            }
            let prefix = match b.kind.as_str() {
                "heading1" => "# ",
                "heading2" => "## ",
                "heading3" => "### ",
                "heading4" => "#### ",
                "quote" => "> ",
                "bullet" => "• ",
                "numbered" => "1. ",
                "checklist" if b.checked => "☑ ",
                "checklist" => "☐ ",
                "toggle" => "▸ ",
                "callout" => "💡 ",
                _ => "",
            };
            let _ = write!(text, "\n{prefix}{}", b.text);
        }
        text
    }

    async fn verify_live(&self, tx: &mut Transaction<'_, Postgres>) -> Result<(), DomainError> {
        // 문서 잠금 하에서 현재 발행본과 실제 페이지·블록 집합을 양방향으로 대조한다.
        let valid: bool=sqlx::query_scalar(r#"
            SELECT NOT EXISTS (SELECT FROM docs_wikis WHERE document_id=$1)
            AND NOT EXISTS (SELECT FROM docs_databases WHERE document_id=$1)
            AND NOT EXISTS (SELECT FROM docs_suggestions WHERE document_id=$1)
            AND NOT EXISTS (SELECT FROM docs_threads WHERE document_id=$1 AND anchor_state IS NOT NULL)
            AND (SELECT count(*) FROM docs_threads WHERE document_id=$1)=$4
            AND NOT EXISTS (
                SELECT FROM (SELECT * FROM docs_pages WHERE document_id=$1) p
                FULL JOIN jsonb_to_recordset($2) AS r(id uuid,"parentId" uuid,position int,title text) USING(id)
                WHERE p.id IS NULL OR r.id IS NULL OR p.state<>'active'
                OR (p.parent_id,p.position,p.title) IS DISTINCT FROM (r."parentId",r.position,r.title))
            AND NOT EXISTS (
                SELECT FROM (SELECT * FROM docs_blocks WHERE document_id=$1) b
                FULL JOIN jsonb_to_recordset($3) AS r(id uuid,"pageId" uuid,position int,kind text,checked boolean,"lastSeq" bigint,text text) USING(id)
                WHERE b.id IS NULL OR r.id IS NULL OR b.parent_id IS NOT NULL OR b.marks<>'[]'
                OR b.attachment_id IS NOT NULL OR b.image IS NOT NULL OR b.media IS NOT NULL
                OR b.cells IS NOT NULL OR b.language IS NOT NULL
                OR (b.page_id,b.position,b.kind,b.checked,b.last_seq,b.body)
                    IS DISTINCT FROM (r."pageId",r.position,r.kind,r.checked,r."lastSeq",r.text))"#)
            .bind(self.document_id).bind(Json(&self.pages)).bind(Json(&self.blocks)).bind(self.threads.len() as i64)
            .fetch_one(&mut **tx).await.map_err(db_error)?;
        if !valid {
            return Err(unsupported());
        }
        Ok(())
    }
}

struct Plan {
    old: Snapshot,
    current: Snapshot,
    review: VersionReview,
}

impl PgDocsRepository {
    async fn compare_version(
        &self,
        history: &History,
        access: DocumentAccess,
        revision: Uuid,
    ) -> Result<Plan, DomainError> {
        let (before, latest) = history.pair(revision)?;
        let old = self.read_checked(before, Snapshot::decode).await?;
        let current = self.read_checked(latest, Snapshot::decode).await?;
        // 페이지의 식별자와 상위 관계는 공유·댓글·구독이 가리키는 대상이다.
        let parents = |doc: &Snapshot| {
            doc.pages
                .iter()
                .map(|p| (p.id, p.parent_id))
                .collect::<HashMap<_, _>>()
        };
        if parents(&old) != parents(&current) {
            return Err(unsupported());
        }
        let live: HashMap<_, _> = current.blocks.iter().map(|b| (b.id, b)).collect();
        let mut added = 0;
        let mut changed = old.pages != current.pages || old.title != current.title;
        for b in &old.blocks {
            if let Some(now) = live.get(&b.id) {
                if b.page_id != now.page_id || b.last_seq > now.last_seq {
                    return Err(unsupported());
                }
                changed |= (b.position, &b.kind, b.checked, &b.text)
                    != (now.position, &now.kind, now.checked, &now.text);
            } else {
                added += 1;
            }
        }
        let removed = current.blocks.len() + added - old.blocks.len();
        if !changed && added + removed == 0 {
            return Err(DomainError::Unprocessable {
                code: "RESTORE_UNCHANGED",
                message: "현재 문서와 같습니다.".into(),
            });
        }
        let review = VersionReview {
            base_seq: history.head_seq,
            current: latest.info.id,
            previous_text: old.display(),
            current_text: current.display(),
            added,
            removed,
            review: hex::encode(Sha256::digest(format!(
                "restoreVersion:{}:{}:{}:{}:{}:{}:{}",
                access.session_id,
                access.document_id,
                revision,
                before.digest,
                latest.info.id,
                latest.digest,
                history.head_seq
            ))),
        };
        Ok(Plan {
            old,
            current,
            review,
        })
    }

    pub(in super::super) async fn check_version(
        &self,
        access: DocumentAccess,
        revision: Uuid,
    ) -> Result<VersionReview, DomainError> {
        let history = self.retained(access).await?;
        let plan = self.compare_version(&history, access, revision).await?;
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let latest = self.retained_tx(&mut tx, access, false).await?;
        if history.pair(revision)? != latest.pair(revision)? {
            return Err(resync());
        }
        plan.current.verify_live(&mut tx).await?;
        tx.commit().await.map_err(db_error)?;
        Ok(plan.review)
    }
    pub(in super::super) async fn apply_version(
        &self,
        access: DocumentAccess,
        revision: Uuid,
        request: RestoreParagraph,
    ) -> Result<i64, DomainError> {
        let mut operation = json!({
            "action":"restoreVersion","revision":revision,"current":request.current,
            "review":request.review,"session":hex::encode(Sha256::digest(access.session_id.as_bytes()))
        });
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let history = self.retained_tx(&mut tx, access, false).await?;
        if let Some(seq) = replay(&mut tx, access, &request, &operation).await? {
            return Ok(seq);
        }
        tx.commit().await.map_err(db_error)?;
        if history.current != Some(request.current) || history.head_seq != request.base_seq {
            return Err(resync());
        }
        // 파일을 읽는 동안은 문서 잠금을 보유하지 않는다.
        let plan = self.compare_version(&history, access, revision).await?;
        if plan.review.review != request.review {
            return Err(resync());
        }

        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let latest = self.retained_tx(&mut tx, access, true).await?;
        if let Some(seq) = replay(&mut tx, access, &request, &operation).await? {
            return Ok(seq);
        }
        if history.pair(revision)? != latest.pair(revision)? {
            return Err(resync());
        }
        conflicts::check_folders(&mut tx, plan.current.drive_file_id).await?;
        plan.current.verify_live(&mut tx).await?;
        // 늦은 문단 편집의 사본 검증에는 복원 전 원문 대신 위치·순번·해시만 남긴다.
        let paragraphs=plan.current.blocks.iter().filter(|b| b.kind=="paragraph").map(|b| {
            (b.id.to_string(),json!({"page":b.page_id,"seq":b.last_seq,"digest":hex::encode(Sha256::digest(b.text.as_bytes()))}))
        }).collect::<serde_json::Map<_,_>>();
        operation["paragraphs"] = Value::Object(paragraphs);
        let seq = latest.head_seq + 1;
        let doc = access.document_id;
        let old = plan.old;
        sqlx::query("UPDATE docs_documents SET head_seq=$2, structure_seq=$2 WHERE id=$1")
            .bind(doc)
            .bind(seq)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        sqlx::query("UPDATE docs_pages p SET title=r.title,position=r.position
            FROM jsonb_to_recordset($2) AS r(id uuid,title text,position int) WHERE p.document_id=$1 AND p.id=r.id")
            .bind(doc).bind(Json(&old.pages)).execute(&mut *tx).await.map_err(db_error)?;
        let ids: Vec<_> = old.blocks.iter().map(|b| b.id).collect();
        sqlx::query("DELETE FROM docs_blocks WHERE document_id=$1 AND id<>ALL($2)")
            .bind(doc)
            .bind(&ids)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        sqlx::query(r#"INSERT INTO docs_blocks(document_id,id,page_id,position,kind,checked,body,last_seq)
            SELECT $1,r.id,r."pageId",r.position,r.kind,r.checked,r.text,$3
            FROM jsonb_to_recordset($2) AS r(id uuid,"pageId" uuid,position int,kind text,checked boolean,text text)
            ON CONFLICT (document_id,id) DO UPDATE SET position=excluded.position,kind=excluded.kind,
            checked=excluded.checked,body=excluded.body,last_seq=excluded.last_seq"#)
            .bind(doc).bind(Json(&old.blocks)).bind(seq).execute(&mut *tx).await.map_err(db_error)?;
        // 이전 편집의 실행 취소가 전체 복원 경계를 넘지 않도록 한다. 기존 발행본은 계속 보관한다.
        sqlx::query("DELETE FROM docs_edit_history WHERE document_id=$1")
            .bind(doc)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        sqlx::query("INSERT INTO docs_changes(document_id,seq,actor_id,change_id,block_id,base_seq,body,body_sha256,block_operation)
            VALUES($1,$2,$3,$4,$5,$6,'',$7,$8)")
            .bind(doc).bind(seq).bind(access.member_id).bind(request.change_id).bind(ids[0]).bind(request.base_seq)
            .bind(Sha256::digest(b"").to_vec()).bind(operation.to_string()).execute(&mut *tx).await.map_err(db_error)?;
        sqlx::query("UPDATE drive_items SET name=$1,updated_at=now() WHERE id=$2")
            .bind(old.title)
            .bind(old.drive_file_id)
            .execute(&mut *tx)
            .await
            .map_err(entry_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(seq)
    }
}

async fn replay(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    request: &RestoreParagraph,
    operation: &Value,
) -> Result<Option<i64>, DomainError> {
    let row: Option<(i64, bool)> = sqlx::query_as(
        "SELECT seq,base_seq=$4 AND (block_operation::jsonb - 'paragraphs') IS NOT DISTINCT FROM $5
         FROM docs_changes WHERE document_id=$1 AND actor_id=$2 AND change_id=$3",
    )
    .bind(access.document_id)
    .bind(access.member_id)
    .bind(request.change_id)
    .bind(request.base_seq)
    .bind(operation)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?;
    match row {
        Some((_, false)) => Err(DomainError::Conflict {
            code: "CHANGE_ID_REUSED",
            message: "이미 다른 요청에 사용한 변경 ID입니다.".into(),
        }),
        Some((seq, true)) => Ok(Some(seq)),
        None => Ok(None),
    }
}
