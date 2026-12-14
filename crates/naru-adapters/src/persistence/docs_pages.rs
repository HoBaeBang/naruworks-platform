use super::*;
use naru_core::application::docs::{Page, PageState};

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
        "SELECT id,parent_id,position,title,to_jsonb(state) AS state FROM docs_pages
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
            state: row.get::<Json<PageState>, _>("state").0,
            effective: PageState::Active,
            id: row.get("id"),
            parent_id,
            position: row.get("position"),
            title: row.get("title"),
        });
    }
    let mut stack = children.remove(&None).unwrap_or_default();
    while let Some(mut page) = stack.pop() {
        if !page.effective.inactive() && page.state != PageState::Active {
            page.effective = page.state;
        }
        if let Some(mut nested) = children.remove(&Some(page.id)) {
            for child in &mut nested {
                child.effective = page.effective;
            }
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
        BlockOperation::SetPageState { id, state } => {
            let pages = list(tx, doc).await?;
            let target = pages.iter().find(|p| p.id == *id).ok_or_else(invalid)?;
            // 비활성 페이지는 본문을 열지 않고 루트의 관리 목록에서만 복구한다.
            let origin = if target.state.inactive() {
                None
            } else {
                Some(*id)
            };
            if current != origin
                || (target.state == PageState::Active) == (*state == PageState::Active)
            {
                return Err(invalid());
            }
            ensure_active(tx, doc, target.parent_id).await?;
            sqlx::query("UPDATE docs_pages SET state=$3 WHERE document_id=$1 AND id=$2")
                .bind(doc)
                .bind(id)
                .bind(state.as_str())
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
            ensure_active(tx, doc, *parent_id).await?;
            let pages = list(tx, doc).await?;
            let index: std::collections::HashMap<_, _> = pages.iter().map(|p| (p.id, p)).collect();
            let mut cursor = *parent_id;
            while let Some(parent) = cursor {
                if parent == id {
                    return Err(invalid());
                }
                cursor = index.get(&parent).ok_or_else(invalid)?.parent_id;
            }
            // 이동 위치는 화면에 보이는 형제 기준이다. 같은 부모의 보관·휴지통 자리는 비워 둔다.
            let siblings: Vec<_> = pages.iter().filter(|p| p.parent_id == *parent_id).collect();
            let mut visible: Vec<_> = siblings
                .iter()
                .filter(|p| !p.effective.inactive() && p.id != id)
                .map(|p| p.id)
                .collect();
            let position = usize::try_from(*position).map_err(|_| invalid())?;
            if position > visible.len() {
                return Err(invalid());
            }
            visible.insert(position, id);
            let mut visible = visible.into_iter();
            let mut order = Vec::with_capacity(siblings.len() + 1);
            for sibling in siblings {
                order.push(if sibling.effective.inactive() {
                    sibling.id
                } else {
                    visible.next().ok_or_else(invalid)?
                });
            }
            order.extend(visible);
            let old = index.get(&id).ok_or_else(invalid)?;
            if old.parent_id != *parent_id {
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
            }
            sqlx::query(
                "UPDATE docs_pages p SET parent_id=$2,position=ord.n::int-1
                 FROM unnest($3::uuid[]) WITH ORDINALITY ord(id,n)
                 WHERE p.document_id=$1 AND p.id=ord.id",
            )
            .bind(doc)
            .bind(parent_id)
            .bind(order)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?;
        }
        _ => return Err(invalid()),
    }
    Ok(())
}

// 잠금·보관·휴지통은 문서 접근 회수와 다르다. 409로 원문 보류를 요청한다.
pub(super) async fn ensure_active(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    page: Option<Uuid>,
) -> Result<(), DomainError> {
    let Some(id) = page else { return Ok(()) };
    let blocked: bool = sqlx::query_scalar(
        "WITH RECURSIVE path(id,parent_id,state) AS (
           SELECT id,parent_id,state FROM docs_pages WHERE document_id=$1 AND id=$2
           UNION
           SELECT p.id,p.parent_id,p.state FROM docs_pages p JOIN path c ON p.id=c.parent_id
           WHERE p.document_id=$1
         ) SELECT EXISTS(SELECT 1 FROM path WHERE state<>'active')",
    )
    .bind(doc)
    .bind(id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_error)?;
    if blocked {
        return Err(DomainError::Conflict {
            code: "PAGE_NOT_EDITABLE",
            message: "페이지 상태를 확인해 주세요.".into(),
        });
    }
    Ok(())
}
