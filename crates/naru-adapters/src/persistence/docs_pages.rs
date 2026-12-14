use super::*;
use naru_core::application::docs::Page;

fn invalid() -> DomainError {
    DomainError::Unprocessable {
        code: "INVALID_PAGE",
        message: "페이지 제목과 이동할 위치를 확인해 주세요.".into(),
    }
}

fn title(text: &str) -> Result<&str, DomainError> {
    let name = text.trim();
    if name.is_empty() || name.chars().count() > 200 || text.contains(char::is_control) {
        return Err(invalid());
    }
    Ok(name)
}

pub(crate) async fn list(
    tx: &mut Transaction<'_, Postgres>,
    document: Uuid,
) -> Result<Vec<Page>, DomainError> {
    let rows = sqlx::query(
        "SELECT id,parent_id,position,title FROM docs_pages
        WHERE document_id=$1 ORDER BY parent_id NULLS FIRST,position",
    )
    .bind(document)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    // 형제는 위치 순으로 읽고 스택에는 역순으로 넣어 부모 바로 뒤에 자식을 나열한다.
    let mut children = std::collections::HashMap::<Option<Uuid>, Vec<Page>>::new();
    let mut pages = Vec::with_capacity(rows.len());
    for row in rows.into_iter().rev() {
        let parent_id = row.get("parent_id");
        children.entry(parent_id).or_default().push(Page {
            id: row.get("id"),
            parent_id,
            position: row.get("position"),
            title: row.get("title"),
        });
    }
    let mut stack = children.remove(&None).unwrap_or_default();
    while let Some(page) = stack.pop() {
        if let Some(nested) = children.remove(&Some(page.id)) {
            stack.extend(nested);
        }
        pages.push(page);
    }
    if !children.is_empty() {
        return Err(invalid());
    }
    Ok(pages)
}

// 문서 잠금과 승인 순번 검사가 끝난 뒤 실행한다. 현재 페이지는 읽은 블록으로 한 번 더 확인한다.
pub(super) async fn apply(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    seq: i64,
    change: &BlockChange,
) -> Result<(), DomainError> {
    let doc = access.document_id;
    let current = access.page_id;
    sqlx::query("SELECT 1 FROM docs_blocks WHERE document_id=$1 AND id=$2 AND page_id IS NOT DISTINCT FROM $3")
        .bind(doc).bind(change.block_id).bind(current).fetch_optional(&mut **tx).await.map_err(db_error)?.ok_or_else(resync)?;
    match &change.operation {
        BlockOperation::CreatePage { id, title: name } => {
            if *id == doc || id.is_nil() {
                return Err(invalid());
            }
            sqlx::query(
                "INSERT INTO docs_pages(document_id,id,parent_id,position,title)
                SELECT $1,$2,$3,count(*)::int,$4 FROM docs_pages
                WHERE document_id=$1 AND parent_id IS NOT DISTINCT FROM $3",
            )
            .bind(doc)
            .bind(id)
            .bind(current)
            .bind(title(name)?)
            .execute(&mut **tx)
            .await
            .map_err(entry_error)?;
            sqlx::query(
                "INSERT INTO docs_blocks(document_id,page_id,id,position,body,last_seq)
                VALUES ($1,$2,gen_random_uuid(),0,'',$3)",
            )
            .bind(doc)
            .bind(id)
            .bind(seq)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?;
        }
        BlockOperation::RenamePage { title: name } => {
            sqlx::query("UPDATE docs_pages SET title=$3 WHERE document_id=$1 AND id=$2")
                .bind(doc)
                .bind(current.ok_or_else(invalid)?)
                .bind(title(name)?)
                .execute(&mut **tx)
                .await
                .map_err(db_error)?;
        }
        BlockOperation::MovePage {
            parent_id,
            position,
        } => {
            let id = current.ok_or_else(invalid)?;
            let pages = list(tx, doc).await?;
            let index: std::collections::HashMap<_, _> = pages.iter().map(|p| (p.id, p)).collect();
            let mut cursor = *parent_id;
            while let Some(parent) = cursor {
                if parent == id {
                    return Err(invalid());
                }
                cursor = index.get(&parent).ok_or_else(invalid)?.parent_id;
            }
            let count = pages
                .iter()
                .filter(|p| p.parent_id == *parent_id && p.id != id)
                .count();
            if *position < 0 || *position as usize > count {
                return Err(invalid());
            }
            // 먼저 기존 형제 사이의 빈칸을 닫고, 이동 후의 0 기준 순번을 비운다.
            let old = index.get(&id).ok_or_else(invalid)?;
            sqlx::query(
                "UPDATE docs_pages SET position=position-1 WHERE document_id=$1
                AND parent_id IS NOT DISTINCT FROM $2 AND position>$3",
            )
            .bind(doc)
            .bind(old.parent_id)
            .bind(old.position)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?;
            sqlx::query(
                "UPDATE docs_pages SET position=position+1 WHERE document_id=$1
                AND parent_id IS NOT DISTINCT FROM $2 AND position>=$3 AND id<>$4",
            )
            .bind(doc)
            .bind(parent_id)
            .bind(position)
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?;
            sqlx::query(
                "UPDATE docs_pages SET parent_id=$3,position=$4 WHERE document_id=$1 AND id=$2",
            )
            .bind(doc)
            .bind(id)
            .bind(parent_id)
            .bind(position)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?;
        }
        _ => return Err(invalid()),
    }
    Ok(())
}
