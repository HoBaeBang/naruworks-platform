-- 행에서 거절한 요청에만 상위 페이지 ID와 자동 공유 시점을 남긴다. 기존 사본은 그대로 둔다.
ALTER TABLE docs_conflict_copies
    ADD COLUMN row_path UUID[],
    ADD COLUMN automatic_share_at TIMESTAMPTZ,
    ADD COLUMN revoked BOOLEAN NOT NULL DEFAULT FALSE;

-- 미완료 요청도 무효화한다. 직접 해제 후 새로 공유한 권한이나 다른 회원의 권한은 지우지 않는다.
CREATE FUNCTION docs_revoke_row_copies(doc UUID, actor UUID, page UUID) RETURNS VOID LANGUAGE sql AS $$
    WITH revoked_copies AS (
        UPDATE docs_conflict_copies
        SET revoked=true
        WHERE document_id=doc AND row_path IS NOT NULL AND NOT revoked
          AND (actor IS NULL OR actor_id=actor) AND (page IS NULL OR page=ANY(row_path))
        RETURNING copy_id,actor_id,automatic_share_at
    )
    DELETE FROM member_file_shares s USING revoked_copies c, docs_documents d
    WHERE d.id=c.copy_id AND s.file_id=d.file_id AND s.grantee_member_id=c.actor_id
      AND s.created_at=c.automatic_share_at;
$$;

CREATE FUNCTION docs_limit_row_copies() RETURNS TRIGGER LANGUAGE plpgsql AS $$
DECLARE
    target UUID;
BEGIN
    SELECT page_id INTO STRICT target FROM docs_rows WHERE document_id=NEW.document_id AND id=NEW.row_id;
    PERFORM docs_revoke_row_copies(NEW.document_id,NEW.member_id,target);
    RETURN NULL;
END $$;
CREATE TRIGGER docs_limit_row_copies AFTER INSERT OR UPDATE OF mode ON docs_row_limits
    FOR EACH ROW EXECUTE FUNCTION docs_limit_row_copies();

-- 경로가 바뀌면 원래 행의 제한을 더는 추적할 수 없으므로 자동 공유를 중단한다.
CREATE FUNCTION docs_close_row_path() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='DELETE' OR NEW.state<>'active' OR NEW.parent_id IS DISTINCT FROM OLD.parent_id THEN
        PERFORM docs_revoke_row_copies(OLD.document_id,NULL,OLD.id);
    END IF;
    RETURN NULL;
END $$;
CREATE TRIGGER docs_close_row_path AFTER UPDATE OF state,parent_id OR DELETE ON docs_pages
    FOR EACH ROW EXECUTE FUNCTION docs_close_row_path();

CREATE FUNCTION docs_unshare_row_copies() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='DELETE' OR NEW.role<>'edit' OR NEW.created_at IS DISTINCT FROM OLD.created_at THEN
        PERFORM docs_revoke_row_copies(d.id,OLD.grantee_member_id,NULL)
        FROM docs_documents d WHERE d.file_id=OLD.file_id;
    END IF;
    RETURN NULL;
END $$;
CREATE TRIGGER docs_unshare_row_copies AFTER UPDATE OF role,created_at OR DELETE ON member_file_shares
    FOR EACH ROW EXECUTE FUNCTION docs_unshare_row_copies();

CREATE FUNCTION docs_trash_row_copies() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
    PERFORM docs_revoke_row_copies(d.id,NULL,NULL)
    FROM docs_documents d WHERE d.file_id IN (
        WITH RECURSIVE subtree(id) AS (
            SELECT NEW.id UNION SELECT i.id FROM drive_items i JOIN subtree t ON i.parent_id=t.id
        ) SELECT id FROM subtree
    );
    RETURN NULL;
END $$;
CREATE TRIGGER docs_trash_row_copies AFTER UPDATE OF trashed_at ON drive_items
    FOR EACH ROW WHEN (OLD.trashed_at IS NULL AND NEW.trashed_at IS NOT NULL)
    EXECUTE FUNCTION docs_trash_row_copies();

CREATE FUNCTION docs_delete_row_copies() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
    PERFORM docs_revoke_row_copies(OLD.id,NULL,NULL);
    RETURN OLD;
END $$;
CREATE TRIGGER docs_delete_row_copies BEFORE DELETE ON docs_documents
    FOR EACH ROW EXECUTE FUNCTION docs_delete_row_copies();
