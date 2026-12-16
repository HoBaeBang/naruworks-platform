use super::*;
use naru_core::application::docs::{Page, PageState};
use std::collections::HashMap;

pub(super) fn invalid() -> DomainError {
    DomainError::Unprocessable {
        code: "INVALID_SYNCED_BLOCK",
        message: "연결 가능한 원본 문단과 빈 본문을 선택해 주세요.".into(),
    }
}

pub(super) struct Target {
    pub id: Uuid,
    pub page: Option<Uuid>,
    text: String,
    marks: Vec<InlineMark>,
}

async fn targets(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, Target>, DomainError> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows=sqlx::query("SELECT id,page_id,body,marks FROM docs_blocks b WHERE b.document_id=$1 AND b.id=ANY($2)
        AND b.kind='paragraph' AND NOT EXISTS(SELECT FROM docs_databases d WHERE d.document_id=$1 AND d.page_id=b.page_id)")
        .bind(doc).bind(ids).fetch_all(&mut **tx).await.map_err(db_error)?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let id = row.get("id");
            (
                id,
                Target {
                    id,
                    page: row.get("page_id"),
                    text: row.get("body"),
                    marks: row.get::<Json<Vec<InlineMark>>, _>("marks").0,
                },
            )
        })
        .collect())
}

// 페이지 목록은 이미 현재 회원의 행 제한과 상위 페이지 상태를 반영한다.
// 접근할 수 없으면 본문·서식뿐 아니라 참조에 저장한 원본 ID도 반환하지 않는다.
pub(super) async fn resolve(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    blocks: &mut [Paragraph],
    pages: &[Page],
    head: &DocumentHead,
) -> Result<(), DomainError> {
    let ids = blocks
        .iter()
        .filter(|p| p.kind == "synced")
        .filter_map(|p| p.text.parse().ok())
        .collect::<Vec<_>>();
    let sources = targets(tx, doc, &ids).await?;
    for p in blocks.iter_mut().filter(|p| p.kind == "synced") {
        let raw = std::mem::take(&mut p.text);
        p.marks.clear();
        let Some(t) = raw.parse::<Uuid>().ok().and_then(|id| sources.get(&id)) else {
            continue;
        };
        if t.page.is_some_and(|id| {
            !pages
                .iter()
                .any(|page| page.id == id && page.effective == PageState::Active)
        }) {
            continue;
        }
        let editable = head.can_edit && t.page.is_none_or(|id| !head.rows.read_only.contains(&id));
        p.synced = Some((t.id, t.page, editable));
        p.text.clone_from(&t.text);
        p.marks = t
            .marks
            .iter()
            .map(|m| InlineMark {
                kind: m.kind.clone(),
                value: m.value.clone(),
                start: m.start,
                end: m.end,
            })
            .collect();
    }
    Ok(())
}

// 재전송도 원본과 참조 양쪽의 현재 편집 권한을 다시 검사한다.
pub(super) async fn authorize(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    head: &DocumentHead,
    op: &BlockOperation,
) -> Result<Option<Target>, DomainError> {
    let source = match op {
        BlockOperation::LinkSynced { source }
        | BlockOperation::DetachSynced { source }
        | BlockOperation::EditSynced { source, .. } => *source,
        _ => return Ok(None),
    };
    let doc = access.document_id;
    pages::ensure_body_editable(tx, doc, access.page_id).await?;
    let t = targets(tx, doc, &[source])
        .await?
        .remove(&source)
        .ok_or_else(invalid)?;
    if t.page
        .is_some_and(|p| head.rows.hidden.contains(&p) || head.rows.read_only.contains(&p))
    {
        return Err(invalid());
    }
    pages::ensure_body_editable(tx, doc, t.page).await?;
    if matches!(op, BlockOperation::DetachSynced { .. }) && access.page_id != t.page {
        // 제한된 행에서 다른 권한 범위로 본문을 복제하지 않는다.
        let restricted=sqlx::query_scalar::<_,bool>("WITH RECURSIVE path(id,parent_id) AS (
            SELECT id,parent_id FROM docs_pages WHERE document_id=$1 AND id=$2
            UNION SELECT p.id,p.parent_id FROM docs_pages p JOIN path a ON p.id=a.parent_id WHERE p.document_id=$1
        ) SELECT EXISTS(SELECT FROM docs_rows r JOIN path a ON r.page_id=a.id WHERE r.document_id=$1)")
        .bind(doc).bind(t.page).fetch_one(&mut **tx).await.map_err(db_error)?;
        if restricted {
            return Err(invalid());
        }
    }
    Ok(Some(t))
}

pub(super) async fn apply(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    seq: i64,
    block: Uuid,
    t: Target,
    op: &BlockOperation,
) -> Result<(), DomainError> {
    let doc = access.document_id;
    if block == t.id {
        return Err(invalid());
    }
    if matches!(op, BlockOperation::LinkSynced { .. }) {
        let count=sqlx::query("UPDATE docs_blocks b SET kind='synced',body=$4,last_seq=$5 WHERE b.document_id=$1 AND b.id=$2
            AND b.page_id IS NOT DISTINCT FROM $3 AND kind='paragraph' AND body='' AND marks='[]'::jsonb
            AND NOT EXISTS(SELECT FROM docs_blocks c WHERE c.document_id=$1 AND (c.parent_id=$2 OR (c.kind='synced' AND c.body=$2::uuid::text)))")
            .bind(doc).bind(block).bind(access.page_id).bind(t.id.to_string()).bind(seq).execute(&mut **tx).await.map_err(db_error)?.rows_affected();
        return if count == 1 { Ok(()) } else { Err(invalid()) };
    }
    let connected=sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT FROM docs_blocks WHERE document_id=$1 AND id=$2 AND page_id IS NOT DISTINCT FROM $3 AND kind='synced' AND body=$4)")
        .bind(doc).bind(block).bind(access.page_id).bind(t.id.to_string()).fetch_one(&mut **tx).await.map_err(db_error)?;
    if !connected {
        return Err(invalid());
    }
    let (dest, body, marks) = match op {
        BlockOperation::DetachSynced { .. } => (block, t.text, t.marks),
        BlockOperation::EditSynced {
            start, end, text, ..
        } => {
            if text.contains('\0') || text.len() > 65536 {
                return Err(invalid());
            }
            let range = TextRange {
                start: *start,
                end: *end,
            };
            let body = range.splice(t.text, text)?;
            let marks = inline::splice(t.marks, range, text.encode_utf16().count() as i32);
            (t.id, body, marks)
        }
        _ => return Err(invalid()),
    };
    sqlx::query("UPDATE docs_blocks SET kind='paragraph',body=$3,marks=$4,last_seq=$5 WHERE document_id=$1 AND id=$2")
        .bind(doc).bind(dest).bind(body).bind(Json(marks)).bind(seq).execute(&mut **tx).await.map_err(db_error)?;
    Ok(())
}
