use super::*;
use naru_core::application::docs::{DatabaseChange, Page, PageState};

fn invalid() -> DomainError {
    DomainError::Unprocessable {
        code: "INVALID_PAGE",
        message: "페이지 제목과 이동할 위치를 확인해 주세요.".into(),
    }
}

pub(super) fn title(text: &str) -> Result<&str, DomainError> {
    let name = text.trim();
    if name.is_empty() || name.chars().count() > 200 || text.contains(char::is_control) {
        return Err(invalid());
    }
    Ok(name)
}

pub(super) async fn outline(
    tx: &mut Transaction<'_, Postgres>,
    document: Uuid,
    hidden: &[Uuid],
) -> Result<Vec<OutlinePage>, DomainError> {
    // 제목 열에는 제한을 설정할 수 없다. 다른 속성이나 값, 본문은 조회하지 않는다.
    let rows = sqlx::query(
        "SELECT p.id, p.parent_id, p.title, d.id IS NOT NULL AS database, r.id IS NOT NULL AS row_page
         FROM docs_pages p
         LEFT JOIN docs_databases d ON d.document_id=p.document_id AND d.page_id=p.id
         LEFT JOIN docs_rows r ON r.document_id=p.document_id AND r.page_id=p.id
         WHERE p.document_id=$1 AND p.state IN ('active','locked') AND p.id<>ALL($2)
         ORDER BY p.parent_id NULLS FIRST,p.position"
    ).bind(document).bind(hidden).fetch_all(&mut **tx).await.map_err(db_error)?;
    let mut children = std::collections::HashMap::<_, Vec<_>>::new();
    for row in rows.into_iter().rev() {
        let parent_id = row.get("parent_id");
        children.entry(parent_id).or_default().push(OutlinePage {
            id: row.get("id"),
            parent_id,
            title: row.get("title"),
            kind: if row.get("database") {
                "database"
            } else if row.get("row_page") {
                "row"
            } else {
                "page"
            },
        });
    }
    // 루트에서 도달 가능한 가지만 보내 보관·휴지통 아래의 활성 자손까지 제외한다.
    let mut pages = Vec::new();
    let mut stack = children.remove(&None).unwrap_or_default();
    while let Some(page) = stack.pop() {
        if let Some(nested) = children.remove(&Some(page.id)) {
            stack.extend(nested);
        }
        pages.push(page);
    }
    Ok(pages)
}

pub(crate) async fn list(
    tx: &mut Transaction<'_, Postgres>,
    document: Uuid,
    limited_sources: &[Uuid],
    limits: &naru_core::application::docs::RowLimits,
) -> Result<Vec<Page>, DomainError> {
    // 이전 스키마로 저장된 원본도 이행 전후 같은 조회 경로에서 전체 페이지로 읽는다.
    let rows = sqlx::query(
        "SELECT p.id,p.parent_id,p.position,p.title,to_jsonb(p.state) AS state,
                COALESCE((to_jsonb(d)->>'is_inline')::boolean,false) AS is_inline,
                d.shared_structure_editable,d.structure_locked,COALESCE(d.id,r.source_id) AS source_id,t.id AS title_property_id,r.id AS row_id
         FROM docs_pages p
         LEFT JOIN docs_databases d ON d.document_id=p.document_id AND d.page_id=p.id
         LEFT JOIN docs_properties t ON t.document_id=d.document_id AND t.source_id=d.id AND t.kind='title'
         LEFT JOIN docs_rows r ON r.document_id=p.document_id AND r.page_id=p.id
         WHERE p.document_id=$1 AND p.id<>ALL($2) ORDER BY p.parent_id NULLS FIRST,p.position",
    )
    .bind(document)
    .bind(&limits.hidden)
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
            views: Vec::new(),
            verifications: Default::default(),
            my_task: false,
            automations: Vec::new(),
            row_templates: Vec::new(),
            sprints: Vec::new(),
            sprint_id: None,
            task_links: Vec::new(),
            reactions: Vec::new(),
            button_runs: Default::default(),
            files: Default::default(),
            linked_source_ids: Vec::new(),
            inline: row.get("is_inline"),
            effective: PageState::Active,
            properties: Vec::new(),
            values: Default::default(),
            shared_structure_editable: row.get("shared_structure_editable"),
            columns_limited: row.get::<Option<Uuid>, _>("title_property_id").is_some()
                && row
                    .get::<Option<Uuid>, _>("source_id")
                    .is_some_and(|source| limited_sources.contains(&source)),
            row_read_only: limits.read_only.contains(&row.get("id")),
            rows_limited: row.get::<Option<Uuid>, _>("title_property_id").is_some()
                && row
                    .get::<Option<Uuid>, _>("source_id")
                    .is_some_and(|s| limits.sources.contains(&s)),
            protected_branch: false,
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
    // 숨은 자손을 걸러내기 전에 제한 원본과 모든 상위 가지, 각 원본의 직속 행을 표시한다.
    let restricted: std::collections::HashSet<_> = pages
        .iter()
        .filter(|page| page.shared_structure_editable == Some(false) || page.columns_limited)
        .map(|page| page.id)
        .collect();
    if !restricted.is_empty() || limits.seq > 0 {
        let mut ancestors = std::collections::HashSet::new();
        for page in pages.iter_mut().rev() {
            page.protected_branch = page.rows_limited
                || page.row_read_only
                || restricted.contains(&page.id)
                || ancestors.contains(&page.id)
                || (page.row_id.is_some()
                    && page.parent_id.is_some_and(|id| restricted.contains(&id)));
            if page.protected_branch
                && let Some(parent) = page.parent_id
            {
                ancestors.insert(parent);
            }
        }
    }
    Ok(pages)
}

pub(super) fn structure_forbidden() -> DomainError {
    DomainError::Forbidden {
        code: "DATABASE_STRUCTURE_FORBIDDEN",
        message: "이 데이터베이스의 구조는 문서 소유자만 변경할 수 있습니다.".into(),
    }
}

fn database_guard() -> DomainError {
    DomainError::Unprocessable {
        code: "INVALID_DATABASE_OPERATION",
        message: "데이터베이스와 행의 연결을 유지할 수 없는 작업입니다.".into(),
    }
}

pub(super) async fn source_for_page(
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

// 승인 기록은 현재 페이지에 남기고, DB 명령만 직속 인라인 원본이나 직접 연결한 원본에서 실행한다.
// 재전송은 표시 해제를 이미 승인한 경우에만 해제된 원본과의 연결을 인정한다.
pub(super) async fn database_target(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    operation: &BlockOperation,
    head: &DocumentHead,
    replay: bool,
) -> Result<Option<Uuid>, DomainError> {
    use BlockOperation::*;
    let doc = access.document_id;
    let parent = access.page_id;
    let (source, created) = match operation {
        Database {
            linked: true,
            inline: false,
            source_id,
            change:
                DatabaseChange::SaveView { .. }
                | DatabaseChange::DeleteView { .. }
                | DatabaseChange::ChangeRelations { .. }
                | DatabaseChange::SaveAutomation { .. }
                | DatabaseChange::ChangeAutomation { .. }
                | DatabaseChange::SetRowRepeat { .. }
                | DatabaseChange::ChangeRowRepeat { .. }
                | DatabaseChange::SaveRowTemplate { .. }
                | DatabaseChange::DeleteRowTemplate { .. }
                | DatabaseChange::ApplyRowTemplate { .. }
                | DatabaseChange::SaveSprint { .. }
                | DatabaseChange::ChangeSprint { .. }
                | DatabaseChange::AssignSprint { .. }
                | DatabaseChange::SetTaskLink { .. }
                | DatabaseChange::SetReaction { .. }
                | DatabaseChange::VerifyRow { .. }
                | DatabaseChange::CancelVerification { .. }
                | DatabaseChange::RunButton { .. }
                | DatabaseChange::SetValue { .. }
                | DatabaseChange::ClearValue { .. },
        }
        | CreateRow {
            linked: true,
            inline: false,
            source_id,
            ..
        } => {
            return links::target(tx, access, head, *source_id).await.map(Some);
        }
        Database { linked: true, .. } | CreateRow { linked: true, .. } => {
            return Err(database_guard());
        }
        Database {
            inline: true,
            source_id,
            change,
            ..
        } => {
            if !matches!(
                change,
                DatabaseChange::SetInline { inline: false }
                    | DatabaseChange::SaveAutomation { .. }
                    | DatabaseChange::ChangeAutomation { .. }
                    | DatabaseChange::SetRowRepeat { .. }
                    | DatabaseChange::ChangeRowRepeat { .. }
                    | DatabaseChange::SaveRowTemplate { .. }
                    | DatabaseChange::DeleteRowTemplate { .. }
                    | DatabaseChange::ApplyRowTemplate { .. }
                    | DatabaseChange::SaveSprint { .. }
                    | DatabaseChange::ChangeSprint { .. }
                    | DatabaseChange::AssignSprint { .. }
                    | DatabaseChange::SetTaskLink { .. }
                    | DatabaseChange::SetReaction { .. }
                    | DatabaseChange::VerifyRow { .. }
                    | DatabaseChange::CancelVerification { .. }
                    | DatabaseChange::RunButton { .. }
                    | DatabaseChange::SetValue { .. }
                    | DatabaseChange::ClearValue { .. }
                    | DatabaseChange::SaveButton {
                        property_id: None,
                        ..
                    }
                    | DatabaseChange::SaveCalculation {
                        property_id: None,
                        ..
                    }
                    | DatabaseChange::CreateRelation { .. }
                    | DatabaseChange::SaveView { .. }
                    | DatabaseChange::DeleteView { .. }
                    | DatabaseChange::ChangeRelations { .. }
                    | DatabaseChange::CreateProperty { .. }
            ) {
                return Err(database_guard());
            }
            (Some(*source_id), None)
        }
        CreateRow {
            inline: true,
            source_id,
            ..
        } => (Some(*source_id), None),
        CreateDatabase {
            inline: true, id, ..
        } if replay => (None, Some(*id)),
        _ => return Ok(parent),
    };
    let converted = replay
        && matches!(
            operation,
            Database {
                change: DatabaseChange::SetInline { inline: false },
                ..
            }
        );
    let target: Uuid = sqlx::query_scalar(
        "SELECT d.page_id FROM docs_databases d JOIN docs_pages p ON p.document_id=d.document_id AND p.id=d.page_id
         WHERE d.document_id=$1 AND (d.id=$2 OR d.page_id=$3) AND p.parent_id IS NOT DISTINCT FROM $4
           AND (d.is_inline OR $5)"
    ).bind(doc).bind(source).bind(created).bind(parent).bind(converted)
        .fetch_optional(&mut **tx).await.map_err(db_error)?.ok_or_else(database_guard)?;
    ensure_active(tx, doc, Some(target)).await?;
    Ok(Some(target))
}

// 문서 잠금과 승인 순번 검사가 끝난 뒤 실행한다. 현재 페이지는 읽은 블록으로 한 번 더 확인한다.
pub(super) async fn apply(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    head: &DocumentHead,
    change: &BlockChange,
) -> Result<(), DomainError> {
    let doc = access.document_id;
    let current = access.page_id;
    sqlx::query("SELECT 1 FROM docs_blocks WHERE document_id=$1 AND id=$2 AND page_id IS NOT DISTINCT FROM $3")
        .bind(doc).bind(change.block_id).bind(current).fetch_optional(&mut **tx).await.map_err(db_error)?.ok_or_else(resync)?;
    let current = database_target(tx, access, &change.operation, head, false).await?;
    match &change.operation {
        BlockOperation::SetPageStyle { style } => {
            if current.is_some()
                && sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS(SELECT FROM docs_databases WHERE document_id=$1 AND page_id=$2)
                    OR EXISTS(SELECT FROM docs_rows WHERE document_id=$1 AND page_id=$2)",
                )
                .bind(doc)
                .bind(current)
                .fetch_one(&mut **tx)
                .await
                .map_err(db_error)?
            {
                return Err(database_guard());
            }
            return page_styles::save(tx, access, style).await;
        }
        op if wiki::handles(op) => return wiki::apply(tx, access, head, op).await,
        BlockOperation::Database {
            source_id, change, ..
        } => {
            if matches!(
                change,
                DatabaseChange::SaveView { .. } | DatabaseChange::DeleteView { .. }
            ) {
                return properties::views::edit(
                    tx,
                    access,
                    head,
                    current.ok_or_else(invalid)?,
                    *source_id,
                    change,
                    false,
                )
                .await;
            }
            if links::is_link_change(change) {
                return links::edit(tx, access, head, *source_id, change, false).await;
            }
            if properties::actions::handles(change) {
                return properties::actions::edit(
                    tx,
                    access,
                    head,
                    current.ok_or_else(invalid)?,
                    *source_id,
                    change,
                    None,
                )
                .await;
            }
            if properties::relations::handles(change) {
                columns::authorize(tx, doc, *source_id, access.member_id, change, head).await?;
                return properties::relations::edit(
                    tx,
                    access,
                    head,
                    current.ok_or_else(invalid)?,
                    *source_id,
                    change,
                    false,
                )
                .await;
            }
            properties::apply(
                tx,
                doc,
                current.ok_or_else(invalid)?,
                *source_id,
                change,
                access.member_id,
                head,
            )
            .await?;
        }
        BlockOperation::CreatePage { id, title: name }
        | BlockOperation::CreateDatabase {
            id, title: name, ..
        }
        | BlockOperation::CreateRow {
            id, title: name, ..
        } => {
            let expected = match &change.operation {
                BlockOperation::CreateRow { source_id, .. } => Some(*source_id),
                _ => None,
            };
            insert_page(tx, doc, current, *id, name, expected, head.head_seq + 1).await?;
            if let BlockOperation::CreateDatabase { inline, .. } = change.operation {
                sqlx::query(
                    "WITH source AS (
                        INSERT INTO docs_databases(document_id,page_id,is_inline) VALUES ($1,$2,$3) RETURNING id
                     ) INSERT INTO docs_properties(document_id,source_id,kind) SELECT $1,id,'title' FROM source",
                )
                .bind(doc).bind(id).bind(inline).execute(&mut **tx).await.map_err(db_error)?;
            }
        }
        BlockOperation::SetPageState { id, state } => {
            let pages = list(tx, doc, &head.limited_sources, &head.rows).await?;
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
            if !head.is_owner && target.protected_branch {
                return Err(structure_forbidden());
            }
            sqlx::query("UPDATE docs_pages SET state=$3 WHERE document_id=$1 AND id=$2")
                .bind(doc)
                .bind(id)
                .bind(state.as_str())
                .execute(&mut **tx)
                .await
                .map_err(db_error)?;
        }
        BlockOperation::DuplicatePage {
            id,
            title: name,
            include_data,
        } => {
            if *id == doc || id.is_nil() {
                return Err(invalid());
            }
            duplicate(
                tx,
                doc,
                current.ok_or_else(invalid)?,
                *id,
                title(name)?,
                head,
                *include_data,
            )
            .await?;
        }
        BlockOperation::RenamePage { title: name } => {
            if !head.is_owner && sqlx::query_scalar::<_,bool>(
                "SELECT EXISTS(SELECT 1 FROM docs_databases WHERE document_id=$1 AND page_id=$2 AND (NOT shared_structure_editable OR id=ANY($3) OR id=ANY($4)))",
            ).bind(doc).bind(current).bind(&head.limited_sources).bind(&head.rows.sources).fetch_one(&mut **tx).await.map_err(db_error)? {
                return Err(structure_forbidden());
            }
            let changed = sqlx::query(
                "UPDATE docs_pages SET title=$3 WHERE document_id=$1 AND id=$2 AND title<>$3",
            )
            .bind(doc)
            .bind(current.ok_or_else(invalid)?)
            .bind(title(name)?)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?;
            if changed.rows_affected() > 0 {
                properties::records::edit_page(tx, access, head.head_seq + 1).await?;
            }
        }
        BlockOperation::MovePage {
            parent_id,
            position,
        } => {
            let id = current.ok_or_else(invalid)?;
            if parent_id.is_some_and(|id| {
                head.rows.read_only.contains(&id) || head.rows.hidden.contains(&id)
            }) {
                return Err(rows::forbidden());
            }
            ensure_active(tx, doc, *parent_id).await?;
            let pages = list(tx, doc, &head.limited_sources, &head.rows).await?;
            let index: std::collections::HashMap<_, _> = pages.iter().map(|p| (p.id, p)).collect();
            if !head.is_owner && index.get(&id).is_some_and(|p| p.protected_branch) {
                return Err(structure_forbidden());
            }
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
            // 이동으로 기존 행의 제한을 새로 상속하는 열린 페이지도 즉시 재검사한다.
            if old.parent_id != *parent_id {
                sqlx::query(
                    "WITH RECURSIVE path(id,parent_id) AS (
                        SELECT id,parent_id FROM docs_pages WHERE document_id=$1 AND id=$2
                        UNION ALL SELECT p.id,p.parent_id FROM docs_pages p JOIN path a ON p.id=a.parent_id
                        WHERE p.document_id=$1
                     ) UPDATE docs_row_limits c SET changed_seq=$3 FROM docs_rows r
                     WHERE c.document_id=$1 AND r.document_id=$1 AND c.row_id=r.id AND r.page_id IN (SELECT id FROM path)"
                ).bind(doc).bind(parent_id).bind(head.head_seq+1).execute(&mut **tx).await.map_err(db_error)?;
            }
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
    head: &DocumentHead,
    include_data: Option<bool>,
) -> Result<(), DomainError> {
    // 원본의 상위 경로는 ensure_active에서 검사했다. 자손의 잠금이나 보관을
    // 활성 사본으로 우회하지 못하도록 같은 문서 잠금 안에서 전체 가지를 확인한다.
    let (blocked, has_database, is_row, restricted): (bool, bool, bool, bool) = sqlx::query_as(
        "WITH RECURSIVE branch(id,state) AS (
            SELECT id,state FROM docs_pages WHERE document_id=$1 AND id=$2
            UNION ALL
            SELECT p.id,p.state FROM docs_pages p JOIN branch b ON p.parent_id=b.id
            WHERE p.document_id=$1
         ) SELECT EXISTS(SELECT 1 FROM branch WHERE state<>'active'),
                  EXISTS(SELECT 1 FROM branch b JOIN docs_databases d ON d.page_id=b.id AND d.document_id=$1),
                  EXISTS(SELECT 1 FROM docs_rows WHERE document_id=$1 AND page_id=$2),
                  EXISTS(SELECT 1 FROM branch b JOIN docs_databases d ON d.page_id=b.id
                         WHERE d.document_id=$1 AND (NOT d.shared_structure_editable OR d.id=ANY($3) OR d.id=ANY($4)))",
    )
    .bind(doc)
    .bind(source)
    .bind(&head.limited_sources)
    .bind(&head.rows.sources)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_error)?;
    if !head.is_owner && restricted {
        return Err(structure_forbidden());
    }
    if blocked {
        return Err(DomainError::Conflict {
            code: "PAGE_NOT_EDITABLE",
            message: "잠금·보관·휴지통 상태의 하위 페이지가 있어 복제할 수 없습니다.".into(),
        });
    }

    // 구형 요청이 DB 데이터를 암묵적으로 복사하지 않게 한다. 행 단독 복제는 지원하지 않는다.
    if is_row || has_database != include_data.is_some() {
        return Err(database_guard());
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

    // 같은 명령 안에서 모든 대응 ID를 한 번씩 발급하고 기존 첨부만 참조한다.
    sqlx::query(include_str!("docs_duplicate.sql"))
        .bind(doc)
        .bind(source)
        .bind(copy)
        .bind(name)
        .bind(head.head_seq + 1)
        .bind(include_data.unwrap_or(false))
        .execute(&mut **tx)
        .await
        .map_err(entry_error)?;
    Ok(())
}

pub(super) async fn insert_page(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    current: Option<Uuid>,
    id: Uuid,
    name: &str,
    expected: Option<Uuid>,
    seq: i64,
) -> Result<Option<Uuid>, DomainError> {
    insert_page_entry(tx, doc, current, id, name, expected).await?;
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
        return sqlx::query_scalar(
                    "INSERT INTO docs_rows(document_id,source_id,source_page_id,page_id,created_seq,edited_seq)
                     VALUES ($1,$2,$3,$4,$5,$5) RETURNING id",
                )
                .bind(doc)
                .bind(source)
                .bind(current)
                .bind(id)
                .bind((seq>0).then_some(seq))
                .fetch_optional(&mut **tx)
                .await
                .map_err(db_error);
    }
    Ok(None)
}

pub(super) async fn insert_page_entry(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    current: Option<Uuid>,
    id: Uuid,
    name: &str,
    expected: Option<Uuid>,
) -> Result<(), DomainError> {
    if source_for_page(tx, doc, current).await? != expected {
        return Err(database_guard());
    }
    if id == doc || id.is_nil() {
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
    Ok(())
}
