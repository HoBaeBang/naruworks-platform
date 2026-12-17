-- 행 페이지와 현재 속성의 조합만 사용한다. 삭제된 열은 ID까지 지워 같은 이름·ID의 새 열과 분리한다.
ALTER TABLE docs_threads
    ADD COLUMN property_id UUID,
    ADD COLUMN property_deleted BOOLEAN NOT NULL DEFAULT FALSE,
    ADD CONSTRAINT docs_thread_property_shape CHECK (
        (property_id IS NULL AND NOT property_deleted) OR
        (page_id IS NOT NULL AND anchor_state IS NULL AND (property_deleted = (property_id IS NULL)))
    );
CREATE INDEX docs_property_threads ON docs_threads(document_id,property_id)
    WHERE property_id IS NOT NULL;

-- 열을 지울 때 열 제한도 연쇄 삭제된다. 이후 공유 회원에게는 이 기록을 제공하지 않는다.
CREATE FUNCTION docs_archive_property_threads() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
    UPDATE docs_threads SET property_id=NULL,property_deleted=TRUE,version=version+1
    WHERE document_id=OLD.document_id AND property_id=OLD.id;
    IF FOUND THEN
        UPDATE docs_documents SET thread_seq=thread_seq+1 WHERE id=OLD.document_id;
    END IF;
    RETURN NULL;
END $$;
CREATE TRIGGER docs_archive_property_threads AFTER DELETE ON docs_properties
    FOR EACH ROW EXECUTE FUNCTION docs_archive_property_threads();
