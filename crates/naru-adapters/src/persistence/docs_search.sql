-- 한 스냅샷에서 공유, 상위 폴더, 숨긴 행을 검사한 다음 결과 수를 제한한다.
WITH RECURSIVE documents AS (
    SELECT d.id, i.name::text AS title
    FROM docs_documents d
    JOIN drive_items i ON i.id = d.file_id
    JOIN members owner ON owner.id = i.owner_id
    WHERE d.schema_version = 1 AND i.kind = 'file' AND i.trashed_at IS NULL
      AND owner.withdrawn_at IS NULL AND NOT owner.suspended
      AND ($2::uuid IS NULL OR CASE WHEN $3 = 'backlinks' THEN d.id <> $2 ELSE d.id = $2 END)
      AND (i.owner_id = $1 OR EXISTS (
          SELECT FROM member_file_shares s
          WHERE s.file_id = i.id AND s.grantee_member_id = $1 AND (s.role = 'edit' OR s.download_allowed)
      ))
      AND NOT EXISTS (
          WITH RECURSIVE parents AS (
              SELECT id, parent_id, trashed_at FROM drive_items WHERE id = i.parent_id
              UNION ALL
              SELECT p.id, p.parent_id, p.trashed_at FROM drive_items p JOIN parents a ON p.id = a.parent_id
          ) SELECT FROM parents WHERE trashed_at IS NOT NULL
      )
), visible(document_id, page_id, title, kind, path) AS (
    SELECT id, NULL::uuid, title, 'document'::text, ARRAY[]::text[] FROM documents
    UNION ALL
    SELECT v.document_id, p.id, p.title::text,
           CASE WHEN r.id IS NOT NULL THEN 'row' WHEN db.id IS NOT NULL THEN 'database' ELSE 'page' END,
           array_append(v.path, v.title)
    FROM visible v
    JOIN docs_pages p ON p.document_id = v.document_id AND p.parent_id IS NOT DISTINCT FROM v.page_id
    LEFT JOIN docs_databases db ON db.document_id = p.document_id AND db.page_id = p.id
    LEFT JOIN docs_rows r ON r.document_id = p.document_id AND r.page_id = p.id
    WHERE p.state IN ('active', 'locked') AND NOT EXISTS (
        SELECT FROM docs_row_limits l WHERE l.document_id = p.document_id AND l.row_id = r.id
        AND l.member_id = $1 AND l.mode = 'hidden'
    )
)
SELECT v.document_id, v.page_id, v.title, v.kind, v.path
FROM visible v
WHERE ($4::text IS NULL OR v.kind = $4)
  AND (
    ($3 IN ('title', 'all') AND strpos(lower(normalize(v.title)), lower(normalize($5))) > 0)
    OR ($3 <> 'title' AND EXISTS (
        SELECT FROM docs_blocks b
        WHERE b.document_id = v.document_id AND b.page_id IS NOT DISTINCT FROM v.page_id
          -- 동기화 복사본의 body는 원본 ID다. 검색은 원본이 열릴 때 그 위치에서만 일치한다.
          AND b.kind <> 'synced'
          AND CASE WHEN $3 = 'backlinks' THEN
              b.marks @> jsonb_build_array(jsonb_build_object('kind', 'page', 'value', $2::text))
          WHEN b.kind = 'table' THEN EXISTS (
              SELECT FROM jsonb_array_elements(b.cells) AS line,
                          jsonb_array_elements_text(line) AS cell
              WHERE strpos(lower(normalize(cell)), lower(normalize($5))) > 0
          )
          ELSE strpos(lower(normalize(b.body)), lower(normalize($5))) > 0 END
    ))
  )
ORDER BY v.path, v.title, v.document_id, v.page_id
LIMIT 51
