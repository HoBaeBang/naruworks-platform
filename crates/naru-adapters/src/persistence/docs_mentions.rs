use super::*;

// 검색과 삽입 직전에 같은 권한 조건을 사용한다. 원본의 제목을 선택 당시와 대조하며
// 대상 문서의 본문이나 다른 회원의 정보는 읽지 않는다.
pub(super) async fn targets(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    query: &str,
    target: Option<Uuid>,
) -> Result<Vec<MentionTarget>, DomainError> {
    if query.chars().count() > 255 || query.contains('\0') {
        return Err(DomainError::Unprocessable {
            code: "INVALID_QUERY",
            message: "검색어를 확인해 주세요.".into(),
        });
    }
    let rows=sqlx::query(
        "SELECT d.id,i.name FROM docs_documents d
         JOIN drive_items i ON i.id=d.file_id
         JOIN members owner ON owner.id=i.owner_id
         WHERE d.schema_version=1 AND d.id<>$1 AND ($4::uuid IS NULL OR d.id=$4)
           AND i.kind='file' AND i.trashed_at IS NULL AND owner.withdrawn_at IS NULL
           AND (i.owner_id=$2 OR EXISTS (
               SELECT 1 FROM member_file_shares s WHERE s.file_id=i.id
                 AND s.grantee_member_id=$2 AND (s.role='edit' OR s.download_allowed)))
           AND strpos(lower(i.name),lower($3))>0
           AND NOT EXISTS (
              WITH RECURSIVE parents AS (
                 SELECT id,parent_id,trashed_at FROM drive_items WHERE id=i.parent_id
                 UNION ALL
                 SELECT p.id,p.parent_id,p.trashed_at FROM drive_items p JOIN parents a ON p.id=a.parent_id
              ) SELECT 1 FROM parents WHERE trashed_at IS NOT NULL)
         ORDER BY i.updated_at DESC,d.id LIMIT 12"
    ).bind(access.document_id).bind(access.member_id).bind(query).bind(target)
     .fetch_all(&mut **tx).await.map_err(db_error)?;
    Ok(rows
        .into_iter()
        .map(|r| MentionTarget {
            document_id: r.get("id"),
            title: r.get("name"),
        })
        .collect())
}
