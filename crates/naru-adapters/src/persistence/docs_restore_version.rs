//! 일반 문서의 두 발행본 전체를 대조한다. 일부 블록만 골라 적용하지 않는다.
use super::*;
use crate::persistence::docs_packages::{PackagedStyle, valid_styles};
use naru_core::application::docs::{
    PageStyle, TableCells, VersionReviewBlock, VersionStyleChange, validate_table,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fmt::Write;

const MAX_REVIEW_CELLS: usize = 20_000;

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
    #[serde(default)]
    page_styles: Vec<PackagedStyle>,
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
    #[serde(skip)]
    depth: usize,
    #[serde(skip)]
    parent_position: Option<i32>,
    #[serde(default, deserialize_with = "read_cells")]
    cells: Option<TableCells>,
    kind: String,
    checked: bool,
    #[serde(deserialize_with = "read_marks")]
    marks: Vec<InlineMark>,
    last_seq: i64,
    text: String,
}

// 발행기는 표가 아닌 블록에서 cells를 생략한다. 명시적인 null은 허용하지 않는다.
fn read_cells<'de, D: serde::Deserializer<'de>>(source: D) -> Result<Option<TableCells>, D::Error> {
    TableCells::deserialize(source).map(Some)
}

// 기존 편집기의 UTF-16 경계·색상·겹침 규칙을 그대로 적용한다.
// 원본에서 모르는 속성이 사라지거나 외부 주소·멘션이 되살아나지 않게 한다.
fn read_marks<'de, D: serde::Deserializer<'de>>(source: D) -> Result<Vec<InlineMark>, D::Error> {
    use serde::de::Error;
    let raw = Vec::<Value>::deserialize(source)?;
    if raw.len() > 512 {
        return Err(D::Error::custom("서식 개수 초과"));
    }
    raw.into_iter()
        .map(|item| {
            let mark: InlineMark =
                serde_json::from_value(item.clone()).map_err(D::Error::custom)?;
            if !matches!(
                mark.kind.as_str(),
                "bold" | "italic" | "underline" | "strike" | "code" | "color" | "highlight"
            ) || json!(mark) != item
            {
                return Err(D::Error::custom("지원하지 않는 서식"));
            }
            Ok(mark)
        })
        .collect()
}

impl Block {
    fn valid(&self) -> bool {
        if self.id.is_nil() {
            return false;
        }
        if self.kind == "table" {
            return self.text.is_empty()
                && !self.checked
                && self.marks.is_empty()
                && self
                    .cells
                    .as_ref()
                    .is_some_and(|cells| validate_table(cells).is_ok());
        }
        self.cells.is_none()
            && (self.marks.is_empty()
                || inline::paste(
                    String::new(),
                    Vec::new(),
                    TextRange { start: 0, end: 0 },
                    &self.text,
                    self.marks.clone(),
                )
                .is_ok_and(|(_, marks)| marks == self.marks))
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
        let mut doc: Self = serde_json::from_slice(&bytes).map_err(|_| unsupported())?;
        if doc.schema_version != 1
            || doc.drive_file_id.is_nil()
            || doc.snapshot_seq < 0
            || validate_entry_name(&doc.title)? != doc.title
            || doc.blocks.len() > 2000
            || doc.pages.len() > 200
            || doc.page_styles.len() > doc.pages.len() + 1
            || doc.blocks.iter().map(|b| b.marks.len()).sum::<usize>() > 4096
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
        doc.validate_blocks(&ranks)?;
        doc.page_styles.sort_by_key(|entry| entry.page_id);
        Ok(doc)
    }

    // 각 페이지에서 직전 블록의 조상 경로만 부모가 될 수 있다.
    // 경로에서 제거한 블록은 이미 닫힌 하위 트리이므로 다시 찾아 연결하지 않는다.
    fn validate_blocks(&mut self, ranks: &HashMap<Option<Uuid>, usize>) -> Result<(), DomainError> {
        let mut ancestors: Vec<(Uuid, i32)> = Vec::new();
        let mut cells = 0;
        let mut counts = vec![0; ranks.len()];
        let mut last = 0;
        for block in &mut self.blocks {
            let rank = *ranks.get(&block.page_id).ok_or_else(unsupported)?;
            if !block.valid() || rank < last || block.position != counts[rank] {
                return Err(unsupported());
            }
            if rank != last || block.parent_id.is_none() {
                ancestors.clear();
            }
            if let Some(parent) = block.parent_id {
                while ancestors.last().is_some_and(|(id, _)| *id != parent) {
                    ancestors.pop();
                }
                block.parent_position = Some(ancestors.last().ok_or_else(unsupported)?.1);
            }
            block.depth = ancestors.len();
            if let Some(rows) = &block.cells {
                // 두 발행본의 셀을 검토 화면에 렌더링할 수 있는 범위로 제한한다.
                cells += rows.iter().map(Vec::len).sum::<usize>();
                if cells > MAX_REVIEW_CELLS {
                    return Err(unsupported());
                }
            } else {
                ancestors.push((block.id, block.position));
            }
            counts[rank] += 1;
            last = rank;
        }
        if counts.contains(&0) {
            return Err(unsupported());
        }
        Ok(())
    }

    fn styles(&self) -> impl Iterator<Item = &PackagedStyle> {
        self.page_styles
            .iter()
            .filter(|entry| !entry.style.is_default())
    }

    fn display(&self, other: &Self) -> (String, Vec<InlineMark>, Vec<VersionReviewBlock>) {
        let peers: HashMap<_, _> = other.blocks.iter().map(|b| (b.id, b)).collect();
        let mut blocks = Vec::with_capacity(self.blocks.len());
        let mut marks = Vec::new();
        let mut units = 0;
        let mut counted = 0;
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
                "toggle" => "▾ ",
                "table" => "▦",
                "callout" => "💡 ",
                _ => "",
            };
            text.push('\n');
            units += text[counted..].encode_utf16().count() as i32;
            let start = units;
            text.push_str(prefix);
            units += prefix.encode_utf16().count() as i32;
            marks.extend(b.marks.iter().cloned().map(|mut mark| {
                mark.start += units;
                mark.end += units;
                mark
            }));
            text.push_str(&b.text);
            units += b.text.encode_utf16().count() as i32;
            counted = text.len();
            blocks.push(VersionReviewBlock {
                start,
                end: units,
                position: b.position,
                depth: b.depth,
                parent_position: b.parent_position,
                moved: peers.get(&b.id).is_some_and(|peer| {
                    (b.position, b.parent_id, b.depth)
                        != (peer.position, peer.parent_id, peer.depth)
                }),
                cells: b.cells.clone(),
            });
        }
        (text, marks, blocks)
    }

    async fn verify_live(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        old: &Snapshot,
        revision: Uuid,
    ) -> Result<(), DomainError> {
        // 발행기와 같이 패키지 연결이 누락된 최신 파일도 포함해 현재 포인터를 확인한다.
        let newest: Option<Uuid> = sqlx::query_scalar(
            "SELECT r.id FROM file_revisions r LEFT JOIN docs_packages p ON p.revision_id=r.id
             WHERE r.file_id=$1 AND (p.revision_id IS NOT NULL OR r.object_key LIKE 'docs-packages/%')
             ORDER BY r.revision_no DESC LIMIT 1 FOR SHARE OF r")
            .bind(self.drive_file_id).fetch_optional(&mut **tx).await.map_err(db_error)?;
        if newest != Some(revision) {
            return Err(invalid());
        }
        // 두 발행본의 페이지 집합과 상위 관계가 같고, 아래에서 실제 DB와도 대조한다.
        let targets = pages::list(tx, self.document_id, &[], &Default::default()).await?;
        if !valid_styles(&self.page_styles, &targets) || !valid_styles(&old.page_styles, &targets) {
            return Err(unsupported());
        }
        let live: Vec<Value> = sqlx::query_scalar(
            "SELECT jsonb_build_object('pageId',page_id,'style',style) FROM docs_page_styles
             WHERE document_id=$1 ORDER BY page_id NULLS FIRST FOR SHARE",
        )
        .bind(self.document_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_error)?;
        let live: Vec<PackagedStyle> =
            serde_json::from_value(Value::Array(live)).map_err(|_| unsupported())?;
        if !valid_styles(&live, &targets)
            || !live
                .iter()
                .filter(|e| !e.style.is_default())
                .eq(self.styles())
        {
            return Err(unsupported());
        }
        // 문서 잠금 하에서 현재 발행본과 실제 페이지·블록 집합을 양방향으로 대조한다.
        let valid: bool = sqlx::query_scalar(r#"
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
                FULL JOIN jsonb_to_recordset($3) AS r(id uuid,"pageId" uuid,"parentId" uuid,cells jsonb,position int,kind text,checked boolean,"lastSeq" bigint,text text,marks jsonb) USING(id)
                WHERE b.id IS NULL OR r.id IS NULL OR b.parent_id IS DISTINCT FROM r."parentId" OR b.marks IS DISTINCT FROM r.marks
                OR b.attachment_id IS NOT NULL OR b.image IS NOT NULL OR b.media IS NOT NULL
                OR b.cells IS DISTINCT FROM r.cells OR b.language IS NOT NULL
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
    changed: bool,
}

impl Plan {
    async fn verify(&self, tx: &mut Transaction<'_, Postgres>) -> Result<(), DomainError> {
        self.current
            .verify_live(tx, &self.old, self.review.current)
            .await?;
        if !self.changed {
            return Err(DomainError::Unprocessable {
                code: "RESTORE_UNCHANGED",
                message: "현재 문서와 같습니다.".into(),
            });
        }
        Ok(())
    }

    fn into_review(mut self) -> VersionReview {
        let styles = |entries: Vec<PackagedStyle>| {
            entries
                .into_iter()
                .filter(|entry| !entry.style.is_default())
                .map(|entry| (entry.page_id, entry.style))
                .collect::<HashMap<_, PageStyle>>()
        };
        let mut current = styles(self.current.page_styles);
        let mut previous = styles(self.old.page_styles);
        for (id, title) in std::iter::once((None, None)).chain(
            self.current
                .pages
                .iter()
                .map(|p| (Some(p.id), Some(&p.title))),
        ) {
            let before = previous.remove(&id);
            let now = current.remove(&id);
            if before != now {
                self.review.style_changes.push(VersionStyleChange {
                    page_title: title.cloned(),
                    previous: before,
                    current: now,
                });
            }
        }
        self.review
    }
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
        let mut changed = old.pages != current.pages
            || old.title != current.title
            || !old.styles().eq(current.styles());
        for b in &old.blocks {
            if let Some(now) = live.get(&b.id) {
                if b.page_id != now.page_id || b.last_seq > now.last_seq {
                    return Err(unsupported());
                }
                changed |= b.parent_id != now.parent_id
                    || b.cells != now.cells
                    || b.marks != now.marks
                    || (b.position, &b.kind, b.checked, &b.text)
                        != (now.position, &now.kind, now.checked, &now.text);
            } else {
                added += 1;
            }
        }
        let removed = current.blocks.len() + added - old.blocks.len();
        let (previous_text, previous_marks, previous_blocks) = old.display(&current);
        let (current_text, current_marks, current_blocks) = current.display(&old);
        let review = VersionReview {
            previous_blocks,
            current_blocks,
            style_changes: Vec::new(),
            previous_marks,
            current_marks,
            base_seq: history.head_seq,
            current: latest.info.id,
            previous_text,
            current_text,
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
            changed: changed || added + removed != 0,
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
        plan.verify(&mut tx).await?;
        tx.commit().await.map_err(db_error)?;
        Ok(plan.into_review())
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
        plan.verify(&mut tx).await?;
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
        // 1판의 생략된 배열과 빈 배열은 모두 기본 꾸미기로 되돌린다.
        sqlx::query("DELETE FROM docs_page_styles WHERE document_id=$1")
            .bind(doc)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        sqlx::query(r#"INSERT INTO docs_page_styles(document_id,page_id,style)
            SELECT $1,r."pageId",r.style FROM jsonb_to_recordset($2) AS r("pageId" uuid,style jsonb)"#)
            .bind(doc).bind(Json(old.styles().collect::<Vec<_>>())).execute(&mut *tx).await.map_err(db_error)?;
        let ids: Vec<_> = old.blocks.iter().map(|b| b.id).collect();
        sqlx::query("DELETE FROM docs_blocks WHERE document_id=$1 AND id<>ALL($2)")
            .bind(doc)
            .bind(&ids)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        sqlx::query(r#"INSERT INTO docs_blocks(document_id,id,page_id,parent_id,cells,position,kind,checked,body,last_seq,marks)
            SELECT $1,r.id,r."pageId",r."parentId",r.cells,r.position,r.kind,r.checked,r.text,$3,r.marks
            FROM jsonb_to_recordset($2) AS r(id uuid,"pageId" uuid,"parentId" uuid,cells jsonb,position int,kind text,checked boolean,text text,marks jsonb)
            ON CONFLICT (document_id,id) DO UPDATE SET position=excluded.position,kind=excluded.kind,
            parent_id=excluded.parent_id,cells=excluded.cells,checked=excluded.checked,body=excluded.body,last_seq=excluded.last_seq,marks=excluded.marks"#)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn docs_restore_version_checks_optional_styles_and_required_targets() {
        let mut raw = json!({"schemaVersion":1,"documentId":Uuid::new_v4(),"driveFileId":Uuid::new_v4(),
            "title":"봄","snapshotSeq":1,"threadSeq":0,"blocks":[]});
        let styles =
            |data: &Value| serde_json::from_value::<Snapshot>(data.clone()).map(|s| s.page_styles);
        assert!(styles(&raw).unwrap().is_empty());
        raw["pageStyles"] = json!([]);
        assert!(styles(&raw).unwrap().is_empty());
        let style = json!({"icon":"book","cover":"sea","font":"serif","width":"wide"});
        raw["pageStyles"] = json!([{"style":style}]);
        assert!(styles(&raw).is_err());
        let root = json!({"pageId":null,"style":style});
        raw["pageStyles"] = json!([root]);
        assert!(valid_styles(&styles(&raw).unwrap(), &[]));
        raw["pageStyles"] = json!([root, root]);
        assert!(!valid_styles(&styles(&raw).unwrap(), &[]));
        raw["pageStyles"] = json!([{"pageId":Uuid::new_v4(),"style":style}]);
        assert!(!valid_styles(&styles(&raw).unwrap(), &[]));
    }

    #[test]
    fn docs_restore_version_rejects_incomplete_trees_and_tables() {
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let c = Uuid::new_v4();
        let page = Uuid::new_v4();
        let make = |id: Uuid, position: i32, parent: Option<Uuid>| {
            json!({
                "id":id,"position":position,"parentId":parent,"kind":"paragraph",
                "checked":false,"marks":[],"lastSeq":0,"text":""
            })
        };
        let valid = |blocks: Value, ranks: &HashMap<Option<Uuid>, usize>| {
            serde_json::from_value::<Snapshot>(json!({"schemaVersion":1,"documentId":Uuid::new_v4(),
                "driveFileId":Uuid::new_v4(),"title":"전시","snapshotSeq":0,"threadSeq":0,"blocks":blocks}))
                .is_ok_and(|mut s| s.validate_blocks(ranks).is_ok())
        };
        let root = HashMap::from([(None, 0)]);
        let first = make(a, 0, None);
        let child = make(b, 1, Some(a));
        assert!(valid(json!([first, child, make(c, 2, Some(b))]), &root));
        assert!(!valid(json!([make(a, 0, Some(b)), child]), &root));
        assert!(!valid(json!([first, make(b, 1, Some(b))]), &root));
        assert!(!valid(
            json!([first, make(b, 1, None), make(c, 2, Some(a))]),
            &root
        ));
        assert!(!valid(json!([first, make(b, 2, Some(a))]), &root));
        let mut across = make(b, 0, Some(a));
        across["pageId"] = json!(page);
        assert!(!valid(
            json!([first, across]),
            &HashMap::from([(None, 0), (Some(page), 1)])
        ));
        let mut table = first.clone();
        table["kind"] = json!("table");
        assert!(!valid(json!([table]), &root));
        for bad in [
            json!(null),
            json!([]),
            json!([["a"], ["b", "c"]]),
            json!([["a\nb"]]),
            json!([[1]]),
        ] {
            table["cells"] = bad;
            assert!(!valid(json!([table]), &root));
        }
        table["cells"] = json!([[""]]);
        assert!(valid(json!([table]), &root));
        assert!(!valid(json!([table, child]), &root));
        for (key, value) in [
            ("kind", json!("paragraph")),
            ("text", json!("누락 위험")),
            ("checked", json!(true)),
            ("marks", json!([{"kind":"bold","start":0,"end":1}])),
            ("sourceId", json!(a)),
        ] {
            let mut bad = table.clone();
            bad[key] = value;
            assert!(!valid(json!([bad]), &root));
        }
        let mut many = Vec::new();
        for i in 0..11 {
            let mut large = make(Uuid::new_v4(), i, None);
            large["kind"] = json!("table");
            large["cells"] = json!(vec![vec![""; 20]; 100]);
            many.push(large);
        }
        assert!(!valid(json!(many), &root));
        many.pop();
        assert!(valid(json!(many), &root));
    }

    #[test]
    fn docs_restore_version_rejects_invalid_marks_and_references() {
        let valid = |marks: Value| {
            serde_json::from_value::<Block>(json!({
                "id":Uuid::new_v4(),"position":0,"parentId":null,"kind":"paragraph","checked":false,
                "text":"봄🌱","marks":marks,"lastSeq":1
            }))
            .is_ok_and(|block| block.valid())
        };
        let bold = json!({"kind":"bold","start":1,"end":3});
        assert!(valid(json!([bold])));
        assert!(!valid(json!([bold, bold])));
        assert!(!valid(json!([{"kind":"italic","start":1,"end":2}])));
        assert!(!valid(
            json!([{"kind":"bold","start":1,"end":3,"extra":true}])
        ));
        assert!(!valid(
            json!([{"kind":"page","start":1,"end":3,"value":Uuid::new_v4()}])
        ));
        assert!(!valid(
            json!([{"kind":"color","start":1,"end":3,"value":"unknown"}])
        ));
    }
}
