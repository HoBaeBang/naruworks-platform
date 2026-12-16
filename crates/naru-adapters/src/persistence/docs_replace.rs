use super::*;

#[derive(serde::Serialize)]
struct Update {
    id: Uuid,
    body: String,
    marks: Vec<InlineMark>,
    cells: Option<TableCells>,
}

// 승인 순번이 일치하는 문서에서 다시 검색한다. 클라이언트가 보낸 본문이나 변경 목록을 신뢰하지 않는다.
pub(super) async fn apply(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    seq: i64,
    first: Uuid,
    request: &inline::Replacement,
) -> Result<(String, Vec<history::State>), DomainError> {
    let doc = access.document_id;
    request.validate()?;
    let rows = sqlx::query(
        "SELECT id,kind,body,marks,cells FROM docs_blocks
        WHERE document_id=$1 AND page_id IS NOT DISTINCT FROM $5 AND ($2 OR id=$3) AND (kind='table' OR strpos(body,$4)>0)
        ORDER BY position",
    )
    .bind(doc)
    .bind(request.all)
    .bind(first)
    .bind(&request.query).bind(access.page_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    let mut updates = Vec::new();
    for row in rows {
        let kind: &str = row.get("kind");
        if matches!(
            kind,
            "attachment"
                | "synced"
                | "bookmark"
                | "columns"
                | "tabs"
                | "column"
                | "tab"
                | "toc"
                | "divider"
        ) || (is_source(kind) && !request.sources)
        {
            continue;
        }
        let mut update = Update {
            id: row.get("id"),
            body: row.get("body"),
            marks: row.get::<Json<Vec<InlineMark>>, _>("marks").0,
            cells: row.get::<Option<Json<TableCells>>, _>("cells").map(|v| v.0),
        };
        if let Some(cells) = &mut update.cells {
            let mut changed = false;
            for (r, line) in cells.iter_mut().enumerate() {
                for (c, cell) in line.iter_mut().enumerate() {
                    if request.all || request.cell == Some([r, c]) {
                        changed |= request.apply(cell, &mut Vec::new())?;
                    }
                }
            }
            if !changed {
                continue;
            }
            validate_table(cells)?;
        } else if request.cell.is_some() || !request.apply(&mut update.body, &mut update.marks)? {
            continue;
        }
        updates.push(update);
    }
    let anchor = updates
        .first()
        .filter(|u| u.id == first)
        .ok_or_else(invalid)?;
    let ids: Vec<_> = updates.iter().map(|u| u.id).collect();
    let before = history::capture(tx, access, &ids, seq, None).await?;
    sqlx::query(
        "UPDATE docs_blocks b SET body=u.body,marks=u.marks,cells=u.cells,last_seq=$3
        FROM jsonb_to_recordset($2::jsonb) AS u(id uuid,body text,marks jsonb,cells jsonb)
        WHERE b.document_id=$1 AND b.id=u.id",
    )
    .bind(doc)
    .bind(Json(&updates))
    .bind(seq)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    Ok((anchor.body.clone(), before))
}
