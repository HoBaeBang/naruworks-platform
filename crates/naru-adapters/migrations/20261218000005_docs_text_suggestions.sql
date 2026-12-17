-- 삭제할 원문은 보관하지 않는다. 위치는 현재 본문 기준이고 등록 당시의 문서 순번만 따로 남긴다.
CREATE TABLE docs_suggestions (
    document_id UUID NOT NULL REFERENCES docs_documents(id) ON DELETE CASCADE,
    id UUID NOT NULL,
    page_id UUID,
    block_id UUID NOT NULL,
    base_seq BIGINT NOT NULL CHECK (base_seq>=0),
    anchor_start INTEGER,
    anchor_end INTEGER,
    insertion TEXT CHECK (char_length(insertion) BETWEEN 1 AND 2000),
    author_id UUID REFERENCES members(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    state TEXT NOT NULL DEFAULT 'pending' CHECK (state IN ('pending','accepted','rejected','changed','deleted')),
    accepted_seq BIGINT,
    PRIMARY KEY (document_id,id),
    FOREIGN KEY (document_id,page_id) REFERENCES docs_pages(document_id,id) ON DELETE CASCADE,
    CHECK ((state='accepted')=(accepted_seq IS NOT NULL)),
    CHECK ((state='pending' AND anchor_start IS NOT NULL AND anchor_end IS NOT NULL
            AND anchor_start>=0 AND anchor_end>=anchor_start AND anchor_end<=65536
            AND (anchor_start=anchor_end)=(insertion IS NOT NULL)) OR
           (state<>'pending' AND anchor_start IS NULL AND anchor_end IS NULL))
);
CREATE INDEX docs_suggestions_page ON docs_suggestions(document_id,page_id,created_at);
CREATE INDEX docs_suggestions_pending ON docs_suggestions(document_id,block_id) WHERE state='pending';
CREATE INDEX docs_suggestions_members ON docs_suggestions(author_id,document_id);

-- 블록 저장 뒤에 승인 이력이 기록된다. 단어 검색으로 위치를 추정하지 않는다.
CREATE FUNCTION docs_rebase_suggestions() RETURNS TRIGGER LANGUAGE plpgsql AS $$
DECLARE
    first_unit INTEGER;
    after_unit INTEGER;
    inserted INTEGER;
BEGIN
    IF NOT EXISTS (SELECT FROM docs_suggestions WHERE document_id=OLD.document_id
                   AND block_id=OLD.id AND state='pending') THEN RETURN NULL; END IF;
    IF TG_OP='DELETE' OR OLD.page_id IS DISTINCT FROM NEW.page_id OR NOT docs_thread_text_kind(NEW.kind) THEN
        UPDATE docs_suggestions SET state='deleted',anchor_start=NULL,anchor_end=NULL
        WHERE document_id=OLD.document_id AND block_id=OLD.id AND state='pending';
        RETURN NULL;
    END IF;
    IF OLD.body IS NOT DISTINCT FROM NEW.body THEN RETURN NULL; END IF;
    SELECT applied_start, applied_start + input_end - input_start, inserted_units
    INTO first_unit,after_unit,inserted
    FROM docs_changes
    WHERE document_id=OLD.document_id AND block_id=OLD.id AND page_id IS NOT DISTINCT FROM OLD.page_id
      AND seq=NEW.last_seq AND previous_block_seq=OLD.last_seq AND body=NEW.body;

    -- 삭제 대상이 겹치거나 삽입 지점이 바뀌면 자동 적용을 막는다. 같은 지점에 먼저 쓴 경우도 포함한다.
    UPDATE docs_suggestions SET
        state=CASE WHEN NEW.body='' OR (inserted=0 AND first_unit<=anchor_start AND after_unit>=anchor_end)
                   THEN 'deleted' ELSE 'changed' END,anchor_start=NULL,anchor_end=NULL
    WHERE document_id=OLD.document_id AND block_id=OLD.id AND state='pending' AND
        (first_unit IS NULL OR (first_unit<anchor_end AND after_unit>anchor_start) OR
         (insertion IS NOT NULL AND first_unit<=anchor_start AND after_unit>=anchor_start));
    IF after_unit IS NOT NULL AND inserted<>after_unit-first_unit THEN
        UPDATE docs_suggestions SET
            anchor_start=anchor_start+inserted-(after_unit-first_unit),
            anchor_end=anchor_end+inserted-(after_unit-first_unit)
        WHERE document_id=OLD.document_id AND block_id=OLD.id AND state='pending' AND after_unit<=anchor_start;
    END IF;
    RETURN NULL;
END $$;
CREATE CONSTRAINT TRIGGER docs_suggestions_rebase
AFTER UPDATE OF kind,body,page_id OR DELETE ON docs_blocks
DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION docs_rebase_suggestions();

-- 익명화로 복원 파일의 작성자 키가 바뀌는 문서도 한 번씩 잠근다.
CREATE OR REPLACE FUNCTION docs_forget_thread_member() RETURNS TRIGGER LANGUAGE plpgsql AS $$
DECLARE
    affected UUID;
BEGIN
    IF TG_OP='UPDATE' AND (OLD.purged_at IS NOT NULL OR NEW.purged_at IS NULL) THEN
        RETURN NEW;
    END IF;
    FOR affected IN
        SELECT d.id FROM docs_documents d WHERE d.id IN (
            SELECT document_id FROM docs_thread_comments WHERE author_id=OLD.id
            UNION SELECT document_id FROM docs_suggestions WHERE author_id=OLD.id
            UNION SELECT document_id FROM docs_thread_reactions WHERE member_id=OLD.id
        ) ORDER BY d.id FOR UPDATE OF d
    LOOP
        UPDATE docs_documents SET thread_seq=thread_seq+1 WHERE id=affected;
    END LOOP;
    UPDATE docs_suggestions SET author_id=NULL WHERE author_id=OLD.id;
    UPDATE docs_thread_comments SET author_id=NULL WHERE author_id=OLD.id;
    DELETE FROM docs_thread_reactions WHERE member_id=OLD.id;
    DELETE FROM docs_thread_changes WHERE member_id=OLD.id;
    IF TG_OP='DELETE' THEN RETURN OLD; END IF;
    RETURN NEW;
END $$;
