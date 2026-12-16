use super::*;
use naru_core::application::docs::HistoryTarget;
use std::collections::HashMap;

#[derive(PartialEq, serde::Serialize)]
pub(super) struct State {
    id: Uuid,
    parent_id: Option<Uuid>,
    position: i32,
    kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    attachment_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    image: Option<ImageDescription>,
    #[serde(skip_serializing_if = "Option::is_none")]
    media: Option<Media>,
    checked: bool,
    body: Option<String>,
    marks: Option<Vec<InlineMark>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cells: Option<TableCells>,
}

impl State {
    pub(super) fn text(
        id: Uuid,
        row: &sqlx::postgres::PgRow,
        body: String,
        marks: Vec<InlineMark>,
    ) -> Self {
        Self {
            id,
            parent_id: row.get("parent_id"),
            position: row.get("position"),
            kind: row.get("kind"),
            checked: row.get("checked"),
            body: Some(body),
            marks: Some(marks),
            language: None,
            attachment_id: None,
            image: None,
            media: None,
            cells: None,
        }
    }
}

// 위치만 바뀐 블록의 본문과 셀은 복제하지 않는다. 표를 다른 종류로 변환할 때는 기존 셀을 남긴다.
pub(super) async fn capture(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    body_ids: &[Uuid],
    seq: i64,
    converting: Option<Uuid>,
) -> Result<Vec<State>, DomainError> {
    let rows = sqlx::query(
        "SELECT id,parent_id,position,kind,language,attachment_id,image,media,checked,
              CASE WHEN id=ANY($2) OR last_seq=$3 OR id=$4 THEN cells END AS cells,
              CASE WHEN id=ANY($2) OR last_seq=$3 OR kind IN ('columns','tabs','column','tab') THEN body END AS body,
              CASE WHEN id=ANY($2) OR last_seq=$3 THEN marks END AS marks
         FROM docs_blocks WHERE document_id=$1 AND page_id IS NOT DISTINCT FROM $5",
    )
    .bind(access.document_id)
    .bind(body_ids)
    .bind(seq)
    .bind(converting)
    .bind(access.page_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    Ok(rows
        .iter()
        .map(|row| State {
            id: row.get("id"),
            parent_id: row.get("parent_id"),
            position: row.get("position"),
            kind: row.get("kind"),
            checked: row.get("checked"),
            body: row.get("body"),
            language: row.get("language"),
            attachment_id: row.get("attachment_id"),
            media: row.get::<Option<Json<Media>>, _>("media").map(|j| j.0),
            image: row
                .get::<Option<Json<ImageDescription>>, _>("image")
                .map(|j| j.0),
            cells: row.get::<Option<Json<TableCells>>, _>("cells").map(|j| j.0),
            marks: row
                .get::<Option<Json<Vec<InlineMark>>>, _>("marks")
                .map(|j| j.0),
        })
        .collect())
}

pub(super) async fn record(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    seq: i64,
    mut before: Vec<State>,
    mut after: Vec<State>,
) -> Result<(), DomainError> {
    let previous: HashMap<_, _> = before.iter().map(|b| (b.id, b)).collect();
    let unchanged: std::collections::HashSet<_> = after
        .iter()
        .filter(|b| previous.get(&b.id) == Some(b))
        .map(|b| b.id)
        .collect();
    before.retain(|b| !unchanged.contains(&b.id));
    after.retain(|b| !unchanged.contains(&b.id));
    // 다른 세션의 편집을 가로질러 복원하지 않는다. 새 입력은 다시 실행할 분기를 닫는다.
    sqlx::query(
        "DELETE FROM docs_edit_history WHERE document_id=$1 AND page_id IS NOT DISTINCT FROM $3 AND (session_id<>$2 OR undone)",
    )
    .bind(access.document_id)
    .bind(access.session_id).bind(access.page_id)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    if before.is_empty() && after.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO docs_edit_history(document_id,seq,session_id,before_blocks,after_blocks,page_id)
         VALUES ($1,$2,$3,$4::jsonb,$5::jsonb,$6)",
    )
    .bind(access.document_id)
    .bind(seq)
    .bind(access.session_id)
    .bind(serde_json::to_string(&before).map_err(|_| resync())?)
    .bind(serde_json::to_string(&after).map_err(|_| resync())?).bind(access.page_id)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    sqlx::query(
        "DELETE FROM docs_edit_history WHERE document_id=$1 AND page_id IS NOT DISTINCT FROM $2 AND seq <=
         (SELECT seq FROM docs_edit_history WHERE document_id=$1 AND page_id IS NOT DISTINCT FROM $2 ORDER BY seq DESC OFFSET 50 LIMIT 1)"
    ).bind(access.document_id).bind(access.page_id).execute(&mut **tx).await.map_err(db_error)?;
    properties::records::edit_page(tx, access, seq).await
}

pub(super) async fn targets(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
) -> Result<(Option<HistoryTarget>, Option<HistoryTarget>), DomainError> {
    let rows=sqlx::query(
        "SELECT h.undone,h.seq,c.block_id FROM docs_edit_history h JOIN docs_changes c USING(document_id,seq)
         WHERE h.document_id=$1 AND h.session_id=$2 AND c.actor_id=$3 AND h.page_id IS NOT DISTINCT FROM $4 ORDER BY h.seq"
    ).bind(access.document_id).bind(access.session_id).bind(access.member_id).bind(access.page_id)
    .fetch_all(&mut **tx).await.map_err(db_error)?;
    let (mut undo, mut redo) = (None, None);
    for row in rows {
        let target = HistoryTarget {
            seq: row.get("seq"),
            block_id: row.get("block_id"),
        };
        if row.get::<bool, _>("undone") {
            redo = Some(target);
            break;
        }
        undo = Some(target);
    }
    Ok((undo, redo))
}

pub(super) async fn restore(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    seq: i64,
    target: HistoryTarget,
    redo: bool,
) -> Result<(), DomainError> {
    let (back, forward) = targets(tx, access).await?;
    let available = if redo { forward } else { back };
    if available != Some(target) {
        return Err(resync());
    }
    // 이력 자료는 서버에서만 만든다. 없어진 블록도 같은 ID로 복원하고 승인 순번은 새로 매긴다.
    let (source, destination) = sqlx::query_as::<_, (String, String)>(
        "UPDATE docs_edit_history SET undone=NOT undone WHERE document_id=$1 AND seq=$2
         RETURNING CASE WHEN undone THEN after_blocks ELSE before_blocks END::text,
                   CASE WHEN undone THEN before_blocks ELSE after_blocks END::text",
    )
    .bind(access.document_id)
    .bind(target.seq)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_error)?;
    sqlx::query(
        "DELETE FROM docs_blocks WHERE document_id=$1 AND id IN (
             SELECT id FROM jsonb_to_recordset($2::jsonb) AS old(id uuid)
             EXCEPT SELECT id FROM jsonb_to_recordset($3::jsonb) AS restored(id uuid))",
    )
    .bind(access.document_id)
    .bind(source)
    .bind(&destination)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    sqlx::query(
        "INSERT INTO docs_blocks(document_id,id,parent_id,position,kind,language,attachment_id,image,media,checked,body,marks,cells,last_seq,page_id)
         SELECT $1,r.id,r.parent_id,r.position,r.kind,r.language,r.attachment_id,r.image,r.media,COALESCE(r.checked,false),COALESCE(r.body,b.body),
                COALESCE(r.marks,CASE WHEN r.body IS NULL THEN b.marks END,'[]'::jsonb),
                CASE WHEN r.kind='table' THEN COALESCE(r.cells,b.cells) END,$3,$4
         FROM jsonb_to_recordset($2::jsonb) AS r(id uuid,parent_id uuid,position int,kind text,language text,attachment_id uuid,image jsonb,media jsonb,checked boolean,body text,marks jsonb,cells jsonb)
         LEFT JOIN docs_blocks b ON b.document_id=$1 AND b.id=r.id
         ON CONFLICT (document_id,id) DO UPDATE SET
            parent_id=excluded.parent_id,position=excluded.position,kind=excluded.kind,language=excluded.language,attachment_id=excluded.attachment_id,image=excluded.image,media=excluded.media,checked=excluded.checked,
            body=excluded.body,marks=excluded.marks,cells=excluded.cells,last_seq=excluded.last_seq"
    ).bind(access.document_id).bind(destination).bind(seq).bind(access.page_id).execute(&mut **tx).await.map_err(db_error)?;
    properties::records::edit_page(tx, access, seq).await
}
