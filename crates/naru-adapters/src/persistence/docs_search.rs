use super::*;
use naru_core::application::docs::{SearchHit, SearchRequest};

pub(super) async fn search(
    repo: &PgDocsRepository,
    session: &SessionRecord,
    search: SearchRequest,
) -> Result<Vec<SearchHit>, DomainError> {
    let query = search.query.trim();
    let backlinks = search.scope == "backlinks";
    if !matches!(
        search.scope.as_str(),
        "title" | "body" | "all" | "backlinks"
    ) || !matches!(
        search.kind.as_deref(),
        None | Some("document" | "page" | "database" | "row")
    ) || query.is_empty() != backlinks
        || (backlinks && search.document_id.is_none())
        || query.chars().count() > 200
        || query.contains('\0')
    {
        return Err(DomainError::Unprocessable {
            code: "INVALID_QUERY",
            message: "검색어와 검색 범위를 확인해 주세요.".into(),
        });
    }
    let mut tx = repo.pool.begin().await.map_err(db_error)?;
    if let Some(document_id) = search.document_id {
        // 역링크는 대상과 출처 모두 열 수 있어야 한다.
        repo.authorize_document(
            &mut tx,
            DocumentAccess {
                document_id,
                page_id: None,
                member_id: session.member_id,
                session_id: session.id,
            },
            false,
        )
        .await?;
    } else {
        repo.authorize_member(&mut tx, session).await?;
    }
    let hits = sqlx::query(include_str!("docs_search.sql"))
        .bind(session.member_id)
        .bind(search.document_id)
        .bind(search.scope)
        .bind(search.kind)
        .bind(query)
        .fetch_all(&mut *tx)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|row| SearchHit {
            document_id: row.get("document_id"),
            page_id: row.get("page_id"),
            title: row.get("title"),
            path: row.get("path"),
            kind: row.get("kind"),
        })
        .collect();
    tx.commit().await.map_err(db_error)?;
    Ok(hits)
}
