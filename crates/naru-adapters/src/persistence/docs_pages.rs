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
        BlockOperation::DuplicatePage { id, title: name } => {
            if *id == doc || id.is_nil() {
                return Err(invalid());
            }
            duplicate(
                tx,
                doc,
                current.ok_or_else(invalid)?,
                *id,
                title(name)?,
                seq,
            )
            .await?;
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

// 문서 잠금 안에서 원본 바로 뒤에 자리를 만든다. 후속 삽입 실패 시 순서도 함께 롤백된다.
async fn duplicate(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    source: Uuid,
    copy: Uuid,
    name: &str,
    seq: i64,
) -> Result<(), DomainError> {
    sqlx::query(
        "UPDATE docs_pages sibling SET position=sibling.position+1
         FROM docs_pages src
         WHERE src.document_id=$1 AND src.id=$2 AND sibling.document_id=$1
           AND sibling.parent_id IS NOT DISTINCT FROM src.parent_id
           AND sibling.position>src.position",
    )
    .bind(doc)
    .bind(source)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;

    // 페이지와 블록의 새 ID를 각각 한 번만 만들어 부모를 다시 연결한다.
    // 본문·표·서식·첨부 참조는 그대로 두고 변경 이력은 복제하지 않는다.
    sqlx::query(
        "WITH RECURSIVE tree(src,dst,parent_id,position,title) AS (
            SELECT id,$3::uuid,parent_id,position+1,$4::text
            FROM docs_pages WHERE document_id=$1 AND id=$2
            UNION ALL
            SELECT p.id,gen_random_uuid(),t.dst,p.position,p.title
            FROM tree t JOIN docs_pages p ON p.parent_id=t.src AND p.document_id=$1
         ), new_pages AS (
            INSERT INTO docs_pages(document_id,id,parent_id,position,title)
            SELECT $1,dst,parent_id,position,title FROM tree
         ), ids AS MATERIALIZED (
            SELECT b.id AS src,gen_random_uuid() AS dst,t.dst AS new_page
            FROM docs_blocks b JOIN tree t ON b.page_id=t.src
            WHERE b.document_id=$1
         )
         INSERT INTO docs_blocks(document_id,page_id,id,parent_id,position,body,kind,language,
                                 checked,marks,cells,attachment_id,image,media,last_seq)
         SELECT $1,i.new_page,i.dst,parent.dst,b.position,b.body,b.kind,b.language,
                b.checked,b.marks,b.cells,b.attachment_id,b.image,b.media,$5
         FROM ids i JOIN docs_blocks b ON b.document_id=$1 AND b.id=i.src
         LEFT JOIN ids parent ON parent.src=b.parent_id AND parent.new_page=i.new_page",
    )
    .bind(doc)
    .bind(source)
    .bind(copy)
    .bind(name)
    .bind(seq)
    .execute(&mut **tx)
    .await
    .map_err(entry_error)?;
    Ok(())
}
