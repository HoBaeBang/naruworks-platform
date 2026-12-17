-- 페이지 댓글은 위치 열이 모두 NULL이다. 원문을 복제하지 않고 사라진 대상의 기록을 유지한다.
ALTER TABLE docs_threads
    ADD COLUMN anchor_block_id UUID,
    ADD COLUMN anchor_base_seq BIGINT CHECK (anchor_base_seq >= 0),
    ADD COLUMN anchor_start INTEGER,
    ADD COLUMN anchor_end INTEGER,
    ADD COLUMN anchor_state TEXT,
    ADD CONSTRAINT docs_thread_anchor_shape CHECK (
        num_nonnulls(anchor_block_id,anchor_base_seq,anchor_start,anchor_end,anchor_state)=0 OR
        (num_nonnulls(anchor_block_id,anchor_base_seq,anchor_state)=3 AND (
            (anchor_state='active' AND anchor_start IS NOT NULL AND anchor_end IS NOT NULL
              AND anchor_start>=0 AND anchor_end>anchor_start AND anchor_end<=65536)
            OR (anchor_state IN ('deleted','changed') AND anchor_start IS NULL AND anchor_end IS NULL)
        )));
CREATE INDEX docs_active_text_threads ON docs_threads(document_id,anchor_block_id)
    WHERE anchor_state='active';

CREATE FUNCTION docs_thread_text_kind(kind TEXT) RETURNS BOOLEAN
LANGUAGE sql IMMUTABLE STRICT AS $$
    SELECT kind IN ('paragraph','heading1','heading2','heading3','heading4',
                    'bullet','quote','numbered','checklist','toggle','callout')
$$;

-- 편집 승인 기록은 블록 저장 뒤에 남을 수 있다. 같은 트랜잭션에서 확정한 좌표로만 보정한다.
CREATE FUNCTION docs_rebase_thread_ranges() RETURNS TRIGGER LANGUAGE plpgsql AS $$
DECLARE
    edit_start INTEGER;
    edit_end INTEGER;
    inserted INTEGER;
BEGIN
    IF NOT EXISTS (SELECT FROM docs_threads WHERE document_id=OLD.document_id
                   AND anchor_block_id=OLD.id AND anchor_state='active') THEN
        RETURN NULL;
    END IF;
    IF TG_OP='DELETE' OR OLD.page_id IS DISTINCT FROM NEW.page_id OR NOT docs_thread_text_kind(NEW.kind) THEN
        UPDATE docs_threads SET anchor_state='deleted',anchor_start=NULL,anchor_end=NULL,version=version+1
        WHERE document_id=OLD.document_id AND anchor_block_id=OLD.id AND anchor_state='active';
        RETURN NULL;
    END IF;
    IF OLD.body IS NOT DISTINCT FROM NEW.body THEN RETURN NULL; END IF;

    SELECT applied_start, applied_start + input_end - input_start, inserted_units
    INTO edit_start,edit_end,inserted
    FROM docs_changes
    WHERE document_id=OLD.document_id AND block_id=OLD.id AND page_id IS NOT DISTINCT FROM OLD.page_id
      AND seq=NEW.last_seq AND previous_block_seq=OLD.last_seq AND body=NEW.body;

    -- 먼저 겹치는 범위를 기록으로 전환한다. 전체 교체나 편집 이력 누락 시 같은 구절을 추정하지 않는다.
    UPDATE docs_threads SET
        anchor_state=CASE WHEN NEW.body='' OR (inserted=0 AND edit_start<=anchor_start
                            AND edit_end>=anchor_end) THEN 'deleted' ELSE 'changed' END,
        anchor_start=NULL,anchor_end=NULL,version=version+1
    WHERE document_id=OLD.document_id AND anchor_block_id=OLD.id AND anchor_state='active'
      AND (edit_start IS NULL OR (edit_start<anchor_end AND edit_end>anchor_start));

    -- 시작 경계에서 삽입하면 선택이 뒤로 밀리고, 끝 경계에서 삽입하면 위치를 유지한다.
    IF edit_end IS NOT NULL AND inserted<>edit_end-edit_start THEN
        UPDATE docs_threads SET
            anchor_start=anchor_start+inserted-(edit_end-edit_start),
            anchor_end=anchor_end+inserted-(edit_end-edit_start),version=version+1
        WHERE document_id=OLD.document_id AND anchor_block_id=OLD.id AND anchor_state='active'
            AND edit_end<=anchor_start;
    END IF;
    RETURN NULL;
END $$;
CREATE CONSTRAINT TRIGGER docs_thread_rebase
AFTER UPDATE OF kind,body,page_id OR DELETE ON docs_blocks
DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION docs_rebase_thread_ranges();
