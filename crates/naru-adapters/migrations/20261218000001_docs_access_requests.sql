-- 주소는 신청자 입력이다. 라우팅할 문서가 없어도 신청자가 보는 결과는 동일하다.
CREATE TABLE docs_access_requests (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    address_id UUID NOT NULL,
    requester UUID NOT NULL REFERENCES members(id) ON DELETE CASCADE,
    target_doc UUID REFERENCES docs_documents(id) ON DELETE SET NULL,
    kind TEXT NOT NULL CHECK (kind IN ('view','comment','suggestion','edit')),
    state TEXT NOT NULL DEFAULT 'pending' CHECK (state IN ('pending','approved','declined')),
    requested_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    CHECK (target_doc = address_id),
    UNIQUE (requester,address_id)
);
CREATE INDEX docs_access_pending ON docs_access_requests(target_doc,requested_at);

-- 공유 변경·회수·재공유 전에 발급한 요청 번호를 다시 사용할 수 없게 한다.
CREATE FUNCTION invalidate_docs_share_request() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
    UPDATE docs_access_requests SET target_doc=NULL
    WHERE requester=COALESCE(NEW.grantee_member_id,OLD.grantee_member_id)
      AND target_doc=(SELECT id FROM docs_documents WHERE file_id=COALESCE(NEW.file_id,OLD.file_id));
    RETURN NULL;
END $$;
CREATE TRIGGER invalidate_docs_share_request
AFTER INSERT OR UPDATE OR DELETE ON member_file_shares
FOR EACH ROW EXECUTE FUNCTION invalidate_docs_share_request();

CREATE FUNCTION invalidate_docs_member_requests() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
    UPDATE docs_access_requests SET target_doc=NULL
    WHERE requester=NEW.id OR target_doc IN (
        SELECT d.id FROM docs_documents d JOIN drive_items i ON i.id=d.file_id WHERE i.owner_id=NEW.id
    );
    RETURN NULL;
END $$;
CREATE TRIGGER invalidate_docs_member_requests
AFTER UPDATE OF suspended,withdrawn_at ON members
FOR EACH ROW WHEN (NEW.suspended OR NEW.withdrawn_at IS NOT NULL)
EXECUTE FUNCTION invalidate_docs_member_requests();

CREATE FUNCTION invalidate_docs_trashed_requests() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
    WITH RECURSIVE subtree(id) AS (
        SELECT NEW.id UNION SELECT i.id FROM drive_items i JOIN subtree t ON i.parent_id=t.id
    )
    UPDATE docs_access_requests SET target_doc=NULL
    WHERE target_doc IN (SELECT id FROM docs_documents WHERE file_id IN (SELECT id FROM subtree));
    RETURN NULL;
END $$;
CREATE TRIGGER invalidate_docs_trashed_requests
AFTER UPDATE OF trashed_at ON drive_items
FOR EACH ROW WHEN (OLD.trashed_at IS NULL AND NEW.trashed_at IS NOT NULL)
EXECUTE FUNCTION invalidate_docs_trashed_requests();
