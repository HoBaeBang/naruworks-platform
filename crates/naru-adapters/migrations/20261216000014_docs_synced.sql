-- 앞선 마이그레이션이 허용한 종류는 그대로 두고 동기화 참조를 추가한다.
DO $$
DECLARE
    allowed text;
BEGIN
    SELECT pg_get_expr(conbin, conrelid) INTO STRICT allowed
      FROM pg_constraint
     WHERE conrelid = 'docs_blocks'::regclass AND conname = 'docs_blocks_kind_check';
    EXECUTE format(
        'ALTER TABLE docs_blocks DROP CONSTRAINT docs_blocks_kind_check,
         ADD CONSTRAINT docs_blocks_kind_check CHECK ((%s) OR kind = ''synced'')',
        allowed
    );
END $$;

-- 참조에는 원문이나 서식을 복사하지 않고 같은 문서의 문단 ID만 저장한다.
-- 삭제·실행 취소 사이에도 참조를 유지하고 조회할 때마다 가시성을 판정한다.
ALTER TABLE docs_blocks ADD CONSTRAINT docs_synced_reference
    CHECK (kind <> 'synced' OR (body::uuid <> id AND marks='[]'::jsonb));
CREATE INDEX docs_synced_target ON docs_blocks(document_id,body) WHERE kind='synced';

-- 원본 페이지와 참조 페이지는 별개로 검증한다. 어느 쪽에서 바꿔도 내용이 달라진 페이지의 검증을 해제한다.
CREATE FUNCTION docs_synced_invalidate() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.kind='paragraph' AND EXISTS (
        SELECT FROM docs_blocks WHERE document_id=NEW.document_id AND kind='synced' AND body=NEW.id::text
    ) THEN
        UPDATE docs_wiki_pages w SET expires_on=NULL WHERE w.document_id=NEW.document_id
          AND w.expires_on IS NOT NULL AND (w.page_id IS NOT DISTINCT FROM NEW.page_id OR EXISTS (
            SELECT FROM docs_blocks b WHERE b.document_id=NEW.document_id AND b.kind='synced'
              AND b.body=NEW.id::text AND b.page_id IS NOT DISTINCT FROM w.page_id));
    END IF;
    RETURN NULL;
END $$;
CREATE TRIGGER docs_synced_change AFTER UPDATE OF body,marks ON docs_blocks
FOR EACH ROW EXECUTE FUNCTION docs_synced_invalidate();
