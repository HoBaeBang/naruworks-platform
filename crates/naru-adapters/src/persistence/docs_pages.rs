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
        "SELECT p.id,p.parent_id,p.position,p.title,to_jsonb(p.state) AS state,
                d.structure_locked,COALESCE(d.id,r.source_id) AS source_id,t.id AS title_property_id,r.id AS row_id
         FROM docs_pages p
         LEFT JOIN docs_databases d ON d.document_id=p.document_id AND d.page_id=p.id
         LEFT JOIN docs_properties t ON t.document_id=d.document_id AND t.source_id=d.id AND t.kind='title'
         LEFT JOIN docs_rows r ON r.document_id=p.document_id AND r.page_id=p.id
         WHERE p.document_id=$1 ORDER BY p.parent_id NULLS FIRST,p.position",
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
            properties: Vec::new(),
            values: Default::default(),
            structure_locked: row.get("structure_locked"),
            source_id: row.get("source_id"),
            title_property_id: row.get("title_property_id"),
            row_id: row.get("row_id"),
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

fn database_guard() -> DomainError {
    DomainError::Unprocessable {
        code: "INVALID_DATABASE_OPERATION",
        message: "데이터베이스와 행의 연결을 유지할 수 없는 작업입니다.".into(),
    }
}

async fn source_for_page(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    page: Option<Uuid>,
) -> Result<Option<Uuid>, DomainError> {
    let Some(page) = page else { return Ok(None) };
    sqlx::query_scalar("SELECT id FROM docs_databases WHERE document_id=$1 AND page_id=$2")
        .bind(doc)
        .bind(page)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_error)
}

// 전체 페이지 DB의 빈 문단은 페이지 명령의 기준으로만 사용한다.
pub(super) async fn ensure_body_editable(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    page: Option<Uuid>,
) -> Result<(), DomainError> {
    ensure_active(tx, doc, page).await?;
    if source_for_page(tx, doc, page).await?.is_some() {
        return Err(database_guard());
    }
    Ok(())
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
        BlockOperation::Database { source_id, change } => {
            properties::apply(tx, doc, current.ok_or_else(invalid)?, *source_id, change).await?;
        }
        BlockOperation::CreatePage { id, title: name }
        | BlockOperation::CreateDatabase { id, title: name }
        | BlockOperation::CreateRow {
            id, title: name, ..
        } => {
            let expected = match &change.operation {
                BlockOperation::CreateRow { source_id, .. } => Some(*source_id),
                _ => None,
            };
            if source_for_page(tx, doc, current).await? != expected {
                return Err(database_guard());
            }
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
            if let Some(source) = expected {
                sqlx::query(
                    "INSERT INTO docs_rows(document_id,source_id,source_page_id,page_id)
                     VALUES ($1,$2,$3,$4)",
                )
                .bind(doc)
                .bind(source)
                .bind(current)
                .bind(id)
                .execute(&mut **tx)
                .await
                .map_err(db_error)?;
            } else if matches!(change.operation, BlockOperation::CreateDatabase { .. }) {
                sqlx::query(
                    "WITH source AS (
                        INSERT INTO docs_databases(document_id,page_id) VALUES ($1,$2) RETURNING id
                     ) INSERT INTO docs_properties(document_id,source_id,kind) SELECT $1,id,'title' FROM source",
                )
                .bind(doc).bind(id).execute(&mut **tx).await.map_err(db_error)?;
            }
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
            ensure_active(tx, doc, *parent_id).await?;
            let pages = list(tx, doc).await?;
            let index: std::collections::HashMap<_, _> = pages.iter().map(|p| (p.id, p)).collect();
            if index.get(&id).is_some_and(|p| p.row_id.is_some())
                || parent_id
                    .and_then(|parent| index.get(&parent))
                    .is_some_and(|p| p.title_property_id.is_some())
            {
                return Err(database_guard());
            }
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

// 문서 잠금 안에서 원본 바로 뒤에 자리를 만든다. 후속 삽입 실패 시 순서도 함께 롤백된다.
async fn duplicate(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    source: Uuid,
    copy: Uuid,
    name: &str,
    seq: i64,
) -> Result<(), DomainError> {
    // 원본의 상위 경로는 ensure_active에서 검사했다. 자손의 잠금이나 보관을
    // 활성 사본으로 우회하지 못하도록 같은 문서 잠금 안에서 전체 가지를 확인한다.
    let (blocked, linked): (bool, bool) = sqlx::query_as(
        "WITH RECURSIVE branch(id,state) AS (
            SELECT id,state FROM docs_pages WHERE document_id=$1 AND id=$2
            UNION ALL
            SELECT p.id,p.state FROM docs_pages p JOIN branch b ON p.parent_id=b.id
            WHERE p.document_id=$1
         ) SELECT EXISTS(SELECT 1 FROM branch WHERE state<>'active'),
                  EXISTS(SELECT 1 FROM branch b JOIN docs_databases d ON d.page_id=b.id AND d.document_id=$1)
                  OR EXISTS(SELECT 1 FROM docs_rows WHERE document_id=$1 AND page_id=$2)",
    )
    .bind(doc)
    .bind(source)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_error)?;
    if linked {
        return Err(database_guard());
    }
    if blocked {
        return Err(DomainError::Conflict {
            code: "PAGE_NOT_EDITABLE",
            message: "잠금·보관·휴지통 상태의 하위 페이지가 있어 복제할 수 없습니다.".into(),
        });
    }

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
