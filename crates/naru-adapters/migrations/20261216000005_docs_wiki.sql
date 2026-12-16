-- 일반 문서에는 행이 없다. 전환을 해제하면 배정·검증만 삭제한다.
CREATE TABLE docs_wikis (
    document_id UUID PRIMARY KEY REFERENCES docs_documents(id) ON DELETE CASCADE,
    scope UUID NOT NULL DEFAULT gen_random_uuid()
);

CREATE TABLE docs_wiki_pages (
    document_id UUID NOT NULL REFERENCES docs_wikis(document_id) ON DELETE CASCADE,
    page_id UUID,
    member_id UUID NOT NULL REFERENCES members(id) ON DELETE CASCADE,
    expires_on DATE,
    UNIQUE NULLS NOT DISTINCT(document_id,page_id),
    FOREIGN KEY (document_id,page_id) REFERENCES docs_pages(document_id,id) ON DELETE CASCADE
);
CREATE INDEX docs_wiki_members ON docs_wiki_pages(member_id,document_id);

-- 회원 ID 대신 위키별 구분 코드와 해당 페이지에서만 쓸 수 있는 선택값을 보낸다.
CREATE FUNCTION docs_wiki_editors(doc uuid, page uuid)
RETURNS TABLE(member_id uuid, label text, choice text)
LANGUAGE sql STABLE AS $$
WITH RECURSIVE path(id) AS (
    SELECT page WHERE page IS NOT NULL
    UNION
    SELECT p.parent_id FROM docs_pages p JOIN path a ON p.id=a.id
    WHERE p.document_id=doc AND p.parent_id IS NOT NULL
), people AS (
    SELECT i.owner_id AS person,'' AS shared FROM docs_documents d JOIN drive_items i ON i.id=d.file_id WHERE d.id=doc
    UNION ALL
    SELECT s.grantee_member_id,extract(epoch FROM s.created_at)::text
    FROM docs_documents d JOIN member_file_shares s ON s.file_id=d.file_id WHERE d.id=doc AND s.role='edit'
), allowed AS (
    SELECT m.id,btrim(coalesce(ms.display_name,m.google_name)) AS name,
        encode(sha256(uuid_send(w.scope)||uuid_send(m.id)),'hex') AS alias,p.shared
    FROM people p JOIN members m ON m.id=p.person LEFT JOIN member_settings ms ON ms.member_id=m.id
    JOIN docs_wikis w ON w.document_id=doc
    WHERE NOT m.suspended AND m.withdrawn_at IS NULL AND m.purged_at IS NULL
      AND NOT EXISTS (SELECT 1 FROM docs_row_limits l JOIN docs_rows r ON r.document_id=l.document_id AND r.id=l.row_id
          JOIN path a ON a.id=r.page_id WHERE l.document_id=doc AND l.member_id=m.id)
)
SELECT id,name||' · '||upper(left(alias,8)),
    encode(sha256(convert_to(alias||coalesce(page,doc)::text||shared||':'||name,'UTF8')),'hex')
FROM allowed WHERE name<>'' AND name !~ '[@＠[:cntrl:]]'
    AND name !~* '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}'
    AND length(regexp_replace(name,'[^0-9]','','g'))<7
$$;

-- 편집 권한을 다시 얻어도 이전 배정과 검증이 살아나지 않아야 한다.
CREATE FUNCTION docs_wiki_revoke_share() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='DELETE' OR NEW.role<>'edit' THEN
        DELETE FROM docs_wiki_pages p USING docs_documents d
        WHERE d.id=p.document_id AND d.file_id=OLD.file_id AND p.member_id=OLD.grantee_member_id;
    END IF;
    RETURN NULL;
END $$;
CREATE TRIGGER docs_wiki_share AFTER DELETE OR UPDATE OF role ON member_file_shares
FOR EACH ROW EXECUTE FUNCTION docs_wiki_revoke_share();

CREATE FUNCTION docs_wiki_revoke_member() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM docs_wiki_pages WHERE member_id=NEW.id;
    RETURN NULL;
END $$;
CREATE TRIGGER docs_wiki_member AFTER UPDATE OF suspended,withdrawn_at,purged_at ON members
FOR EACH ROW WHEN (NEW.suspended OR NEW.withdrawn_at IS NOT NULL OR NEW.purged_at IS NOT NULL)
EXECUTE FUNCTION docs_wiki_revoke_member();

CREATE FUNCTION docs_wiki_recheck_branch() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM docs_wiki_pages p WHERE p.document_id=NEW.document_id AND p.page_id IS NOT NULL
        AND NOT EXISTS(SELECT 1 FROM docs_wiki_editors(p.document_id,p.page_id) e WHERE e.member_id=p.member_id);
    RETURN NULL;
END $$;
CREATE TRIGGER docs_wiki_limit AFTER INSERT OR UPDATE OF mode ON docs_row_limits
FOR EACH ROW EXECUTE FUNCTION docs_wiki_recheck_branch();
CREATE TRIGGER docs_wiki_move AFTER UPDATE OF parent_id ON docs_pages
FOR EACH ROW WHEN (OLD.parent_id IS DISTINCT FROM NEW.parent_id) EXECUTE FUNCTION docs_wiki_recheck_branch();

-- 본문 저장·실행 취소·첨부·제목 변경은 이전 검증을 지운다. 페이지 트리와 독립 DB는 별개다.
CREATE FUNCTION docs_wiki_invalidate() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    UPDATE docs_wiki_pages SET expires_on=NULL WHERE document_id=NEW.document_id
        AND page_id IS NOT DISTINCT FROM NEW.page_id AND expires_on IS NOT NULL;
    RETURN NULL;
END $$;
CREATE TRIGGER docs_wiki_change AFTER INSERT ON docs_changes FOR EACH ROW
WHEN (coalesce(NEW.block_operation::jsonb->>'action','') NOT IN
    ('wiki','database','createPage','createDatabase','createRow','duplicatePage','movePage','setPageState'))
EXECUTE FUNCTION docs_wiki_invalidate();
