-- 기존 삽입·삭제 제안은 format이 NULL이다. 서식은 선택 구간 하나에 적용한다.
ALTER TABLE docs_suggestions ADD COLUMN format JSONB,
    ADD CONSTRAINT docs_suggestion_format CHECK (
        format IS NULL OR (
            insertion IS NULL AND jsonb_typeof(format)='object'
            AND format ?& ARRAY['kind','remove']
            AND jsonb_typeof(format->'remove')='boolean'
            AND format->>'kind' IN ('bold','italic','underline','strike','code','color','highlight')
            AND (CASE WHEN format->>'kind' IN ('color','highlight') AND format->>'remove'='false'
                THEN format->>'value' IN ('blue','red','green','amber')
                ELSE NOT (format ? 'value') END)
        ) IS TRUE
    );
CREATE INDEX docs_pending_formats ON docs_suggestions(document_id,block_id)
    WHERE state='pending' AND format IS NOT NULL;

-- 앞뒤의 서식이 합쳐지거나 나뉘어도 선택 내부가 같으면 충돌하지 않는다.
CREATE FUNCTION docs_selected_format(marks JSONB,kind TEXT,lo INTEGER,hi INTEGER) RETURNS JSONB
LANGUAGE sql IMMUTABLE STRICT AS $$
    SELECT jsonb_agg(jsonb_build_array(greatest((m->>'start')::int,lo),
        least((m->>'end')::int,hi),m->'value') ORDER BY (m->>'start')::int)
    FROM jsonb_array_elements(marks) m
    WHERE m->>'kind'=kind AND (m->>'start')::int<hi AND (m->>'end')::int>lo
$$;

-- 글자 변화는 기존 위치 보정에서 처리한다. 같은 서식이 바뀐 제안은 되돌리더라도 되살리지 않는다.
CREATE FUNCTION docs_invalidate_format_suggestions() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
    UPDATE docs_suggestions SET state='changed',anchor_start=NULL,anchor_end=NULL
    WHERE document_id=OLD.document_id AND block_id=OLD.id AND state='pending' AND format IS NOT NULL
        AND docs_selected_format(OLD.marks,format->>'kind',anchor_start,anchor_end)
            IS DISTINCT FROM docs_selected_format(NEW.marks,format->>'kind',anchor_start,anchor_end);
    RETURN NULL;
END $$;
CREATE CONSTRAINT TRIGGER docs_suggestion_format_change
AFTER UPDATE OF marks ON docs_blocks DEFERRABLE INITIALLY DEFERRED FOR EACH ROW
WHEN (OLD.body IS NOT DISTINCT FROM NEW.body AND OLD.marks IS DISTINCT FROM NEW.marks)
EXECUTE FUNCTION docs_invalidate_format_suggestions();
