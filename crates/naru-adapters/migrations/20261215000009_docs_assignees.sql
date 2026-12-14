ALTER TABLE docs_properties DROP CONSTRAINT docs_property_shape,
    ADD CONSTRAINT docs_property_shape CHECK (
        (kind='title' AND name IS NULL) OR
        (kind IN ('text','number','checkbox','select','multiSelect','status',
                  'date','dateRange','url','email','phone','assignee',
                  'autoNumber','createdBy','createdAt','editedBy','editedAt') AND name IS NOT NULL AND
         char_length(btrim(name)) BETWEEN 1 AND 80 AND name !~ '[[:cntrl:]]')
    );

-- 복제 원본마다 구분 코드를 따로 만든다. 이 값과 회원 연결은 API와 ZIP에 내보내지 않는다.
ALTER TABLE docs_databases ADD COLUMN assignee_scope UUID NOT NULL DEFAULT gen_random_uuid();
CREATE TABLE docs_assignees (
    document_id UUID NOT NULL,
    source_id UUID NOT NULL,
    row_id UUID NOT NULL,
    property_id UUID NOT NULL,
    kind TEXT NOT NULL DEFAULT 'assignee' CHECK(kind='assignee'),
    member_id UUID REFERENCES members(id) ON DELETE SET NULL,
    PRIMARY KEY(document_id,row_id,property_id),
    FOREIGN KEY (document_id,source_id,row_id) REFERENCES docs_rows(document_id,source_id,id) ON DELETE CASCADE,
    FOREIGN KEY (document_id,source_id,property_id,kind)
        REFERENCES docs_properties(document_id,source_id,id,kind) ON DELETE CASCADE
);
CREATE INDEX docs_assignees_property ON docs_assignees(document_id,source_id,property_id);

-- 후보 조회·저장·재열기에서 같은 문서, 상위 행, 대상 행과 열의 조회 권한을 검사한다.
CREATE FUNCTION docs_assignee_choices(doc uuid, src uuid, rid uuid, pid uuid)
RETURNS TABLE (member_id uuid, display_name text, label text, choice text)
LANGUAGE sql STABLE AS $$
WITH RECURSIVE path(id) AS (
    SELECT r.page_id FROM docs_rows r WHERE r.document_id=doc AND r.source_id=src AND r.id=rid
    UNION
    SELECT p.parent_id FROM docs_pages p JOIN path a ON a.id=p.id
    WHERE p.document_id=doc AND p.parent_id IS NOT NULL
), people AS (
    SELECT i.owner_id AS person, '' AS shared, d.assignee_scope
    FROM docs_databases d JOIN docs_documents x ON x.id=d.document_id JOIN drive_items i ON i.id=x.file_id
    WHERE d.document_id=doc AND d.id=src
    UNION ALL
    SELECT s.grantee_member_id,extract(epoch FROM s.created_at)::text,d.assignee_scope
    FROM docs_databases d JOIN docs_documents x ON x.id=d.document_id
    JOIN member_file_shares s ON s.file_id=x.file_id
    WHERE d.document_id=doc AND d.id=src AND (s.role='edit' OR s.download_allowed)
), allowed AS (
    SELECT m.id, btrim(coalesce(ms.display_name,m.google_name)) AS name,
        encode(sha256(uuid_send(p.assignee_scope)||uuid_send(m.id)),'hex') AS alias, p.shared
    FROM people p JOIN members m ON m.id=p.person LEFT JOIN member_settings ms ON ms.member_id=m.id
    WHERE NOT m.suspended AND m.withdrawn_at IS NULL AND m.purged_at IS NULL
        AND NOT EXISTS (SELECT 1 FROM docs_column_limits c WHERE c.document_id=doc AND c.source_id=src
            AND c.member_id=m.id AND c.property_id=pid AND c.mode='hidden')
        AND NOT EXISTS (SELECT 1 FROM docs_row_limits l JOIN docs_rows r
            ON r.document_id=l.document_id AND r.id=l.row_id JOIN path a ON a.id=r.page_id
            WHERE l.document_id=doc AND l.member_id=m.id AND l.mode='hidden')
)
SELECT id,name,name||' · '||upper(left(alias,8)),
    encode(sha256(convert_to(alias||rid::text||pid::text||shared||':'||name,'UTF8')),'hex')
FROM allowed WHERE name<>'' AND name !~ '[@＠[:cntrl:]]'
    AND name !~* '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}'
    AND length(regexp_replace(name,'[^0-9]','','g'))<7
$$;
