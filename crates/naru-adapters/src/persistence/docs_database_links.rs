use super::*;
use naru_core::application::docs::{DatabaseChange, Page, PageState};
use std::collections::{HashMap, HashSet};

fn invalid() -> DomainError {
    DomainError::Unprocessable {
        code: "INVALID_SOURCE_LINK",
        message: "연결할 수 없는 원본입니다. 현재 연결과 대상 페이지를 확인해 주세요.".into(),
    }
}

// HTTP에는 현재 원본과 직접 연결되며 둘 다 보이는 쌍만 싣는다. ZIP은 보관한 원본도 보존한다.
pub(super) async fn load(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    pages: &mut [Page],
    scope: &properties::Scope<'_>,
) -> Result<(), DomainError> {
    let mut visible = HashSet::new();
    let mut hosts = HashMap::new();
    for (index, p) in pages.iter().enumerate() {
        if let Some(id) = p.source_id
            && p.title_property_id.is_some()
        {
            visible.insert(id);
            if matches!(scope, properties::Scope::Package)
                || matches!(scope, properties::Scope::Page(Some(page), _, _) if *page == p.id)
            {
                hosts.insert(id, index);
            }
        }
    }
    // 이행 전 스키마에는 연결이 없으며 기존 원본 조회를 유지한다.
    if hosts.is_empty()
        || !sqlx::query_scalar::<_, bool>("SELECT to_regclass('docs_database_links') IS NOT NULL")
            .fetch_one(&mut **tx)
            .await
            .map_err(db_error)?
    {
        return Ok(());
    }
    let pairs: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT host_id,target_id FROM docs_database_links
         WHERE document_id=$1 AND host_id=ANY($2) AND target_id=ANY($3) ORDER BY position",
    )
    .bind(doc)
    .bind(hosts.keys().copied().collect::<Vec<_>>())
    .bind(visible.into_iter().collect::<Vec<_>>())
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    for (host, target) in pairs {
        pages[hosts[&host]].linked_source_ids.push(target);
    }
    Ok(())
}

// 행과 셀 수정은 연결된 원본의 내용 편집 규칙을 따른다. 구조 잠금은 내용 편집을 막지 않는다.
pub(super) async fn target(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    head: &DocumentHead,
    source: Uuid,
) -> Result<Uuid, DomainError> {
    let doc = access.document_id;
    let id: Uuid = sqlx::query_scalar(
        "SELECT t.page_id FROM docs_database_links l
         JOIN docs_databases h ON h.document_id=l.document_id AND h.id=l.host_id
         JOIN docs_databases t ON t.document_id=l.document_id AND t.id=l.target_id
         WHERE l.document_id=$1 AND h.page_id=$2 AND l.target_id=$3",
    )
    .bind(doc)
    .bind(access.page_id)
    .bind(source)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?
    .ok_or_else(invalid)?;
    if head.rows.hidden.contains(&id) {
        return Err(invalid());
    }
    if head.rows.read_only.contains(&id) {
        return Err(rows::forbidden());
    }
    pages::ensure_active(tx, doc, access.page_id).await?;
    pages::ensure_active(tx, doc, Some(id)).await?;
    Ok(id)
}

pub(super) fn is_link_change(change: &DatabaseChange) -> bool {
    matches!(
        change,
        DatabaseChange::LinkSource { .. }
            | DatabaseChange::UnlinkSource { .. }
            | DatabaseChange::MoveSource { .. }
    )
}

pub(super) async fn edit(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    head: &DocumentHead,
    host: Uuid,
    change: &DatabaseChange,
    replay: bool,
) -> Result<(), DomainError> {
    use DatabaseChange::*;
    let (target, destination) = match *change {
        LinkSource { target_id } => (target_id, Some(host)),
        MoveSource {
            target_id,
            destination_id,
        } if destination_id != host => (target_id, Some(destination_id)),
        UnlinkSource { target_id } => (target_id, None),
        _ => return Err(invalid()),
    };
    if target == host || Some(target) == destination {
        return Err(invalid());
    }
    let doc = access.document_id;
    let pages = pages::list(tx, doc, &head.limited_sources, &head.rows).await?;
    // 같은 회원에게 보이는 원본에서만 출발·도착·대상을 찾는다. 상위 잠금과 행 제한도 함께 확인한다.
    for source in [
        Some(host),
        Some(target),
        destination.filter(|id| *id != host),
    ]
    .into_iter()
    .flatten()
    {
        let page = pages
            .iter()
            .find(|p| p.title_property_id.is_some() && p.source_id == Some(source))
            .ok_or_else(invalid)?;
        if (source == host && Some(page.id) != access.page_id) || page.effective.inactive() {
            return Err(invalid());
        }
        if page.row_read_only
            || (!head.is_owner
                && (page.shared_structure_editable == Some(false)
                    || page.columns_limited
                    || page.rows_limited))
        {
            return Err(pages::structure_forbidden());
        }
        if page.effective != PageState::Active || page.structure_locked == Some(true) {
            return Err(DomainError::Conflict {
                code: "DATABASE_STRUCTURE_LOCKED",
                message: "페이지와 원본의 구조 잠금을 확인해 주세요.".into(),
            });
        }
    }
    if replay {
        return Ok(());
    }
    // 문서 잠금에서 제거와 삽입을 한 번에 처리한다. 실패하면 기존 연결도 복원된다.
    if !matches!(change, LinkSource { .. }) {
        let result = sqlx::query(
            "DELETE FROM docs_database_links WHERE document_id=$1 AND host_id=$2 AND target_id=$3",
        )
        .bind(doc)
        .bind(host)
        .bind(target)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
        if result.rows_affected() != 1 {
            return Err(invalid());
        }
    }
    if let Some(to) = destination {
        // 대상에서 도착 원본으로 돌아오는 경로가 있으면 순환이다. 숨긴 가지도 검사하되 경로를 공개하지 않는다.
        let result = sqlx::query(
            "WITH RECURSIVE reachable(id) AS (
                SELECT $3::uuid UNION
                SELECT l.target_id FROM docs_database_links l JOIN reachable r ON l.host_id=r.id
                WHERE l.document_id=$1
             )
             INSERT INTO docs_database_links(document_id,host_id,target_id)
             SELECT $1,$2,$3 WHERE NOT EXISTS (SELECT 1 FROM reachable WHERE id=$2)
             ON CONFLICT DO NOTHING",
        )
        .bind(doc)
        .bind(to)
        .bind(target)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
        if result.rows_affected() != 1 {
            return Err(invalid());
        }
    }
    Ok(())
}
