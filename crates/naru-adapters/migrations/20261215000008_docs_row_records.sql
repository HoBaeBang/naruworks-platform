-- 번호와 승인 이력의 연결은 열을 지웠다가 다시 만들어도 행에 남는다.
ALTER TABLE docs_properties DROP CONSTRAINT docs_property_shape,
    ADD CONSTRAINT docs_property_shape CHECK (
        (kind='title' AND name IS NULL) OR
        (kind IN ('text','number','checkbox','select','multiSelect','status',
                  'date','dateRange','url','email','phone',
                  'autoNumber','createdBy','createdAt','editedBy','editedAt') AND name IS NOT NULL AND
         char_length(btrim(name)) BETWEEN 1 AND 80 AND name !~ '[[:cntrl:]]')
    );
-- 잠금을 기다리기 전의 트랜잭션 시작 시각 대신 승인 이력 삽입 시각을 사용한다.
ALTER TABLE docs_changes ALTER COLUMN created_at SET DEFAULT statement_timestamp();
ALTER TABLE docs_databases ADD COLUMN last_number BIGINT NOT NULL DEFAULT 0 CHECK (last_number >= 0);
ALTER TABLE docs_rows ADD COLUMN row_number BIGINT CHECK (row_number > 0),
    ADD COLUMN created_seq BIGINT,
    ADD COLUMN edited_seq BIGINT,
    ADD COLUMN edited_property_id UUID,
    ADD FOREIGN KEY (document_id,created_seq) REFERENCES docs_changes(document_id,seq) DEFERRABLE INITIALLY DEFERRED,
    ADD FOREIGN KEY (document_id,edited_seq) REFERENCES docs_changes(document_id,seq) DEFERRABLE INITIALLY DEFERRED,
    ADD CHECK (edited_seq >= created_seq);

WITH numbered AS (
    SELECT r.document_id,r.id,row_number() OVER (
        PARTITION BY r.document_id,r.source_id ORDER BY p.position,r.id
    ) AS n
    FROM docs_rows r JOIN docs_pages p ON p.document_id=r.document_id AND p.id=r.page_id
)
UPDATE docs_rows r SET row_number=n.n
FROM numbered n WHERE r.document_id=n.document_id AND r.id=n.id;
ALTER TABLE docs_rows ALTER COLUMN row_number SET NOT NULL,
    ADD UNIQUE(document_id,source_id,row_number);
UPDATE docs_databases d SET last_number=(
    SELECT count(*) FROM docs_rows r WHERE r.document_id=d.document_id AND r.source_id=d.id
);

-- 예전 복제본의 생성자는 추정하지 않는다. 지문만 있는 셀 변경은 원본에서 어느 행을
-- 수정했는지 모르므로 그보다 최신인 확정 기록만 마지막 수정으로 인정한다.
WITH changes AS MATERIALIZED (
    SELECT document_id,page_id,seq,CASE
        WHEN block_operation IS NULL THEN '{"action":"text"}'::jsonb
        WHEN pg_input_is_valid(block_operation,'jsonb') THEN block_operation::jsonb
    END AS op
    FROM docs_changes WHERE page_id IS NOT NULL
), events AS (
    SELECT r.document_id,r.id,c.seq,true AS creation,NULL::uuid AS property_id
    FROM changes c JOIN docs_rows r ON r.document_id=c.document_id AND r.source_page_id=c.page_id
        AND r.page_id::text=c.op->>'id' AND r.source_id::text=c.op->>'sourceId'
    WHERE c.op->>'action'='createRow'
    UNION ALL
    SELECT r.document_id,r.id,c.seq,false,NULL
    FROM changes c JOIN docs_rows r ON r.document_id=c.document_id AND r.page_id=c.page_id
    WHERE c.op->>'action' NOT IN ('database','createPage','createDatabase','createRow',
        'duplicatePage','movePage','setPageState')
    UNION ALL
    SELECT r.document_id,r.id,c.seq,false,(c.op#>>'{change,propertyId}')::uuid
    FROM changes c JOIN docs_rows r ON r.document_id=c.document_id AND r.id::text=c.op#>>'{change,rowId}'
        AND r.source_id::text=c.op->>'sourceId' AND c.page_id IN (r.page_id,r.source_page_id)
    WHERE c.op->>'action'='database' AND c.op#>>'{change,action}' IN ('setValue','clearValue')
        AND pg_input_is_valid(c.op#>>'{change,propertyId}','uuid')
), latest AS (
    SELECT DISTINCT ON (document_id,id) document_id,id,seq,property_id,
        min(seq) FILTER (WHERE creation) OVER (PARTITION BY document_id,id) AS first_seq
    FROM events ORDER BY document_id,id,seq DESC
), uncertain AS (
    SELECT document_id,page_id,max(seq) AS seq FROM changes
    WHERE op IS NULL OR (op->>'action'='database' AND NOT op ? 'change')
    GROUP BY document_id,page_id
), known AS (
    SELECT r.document_id,r.id,l.first_seq,l.seq,l.property_id,
        l.seq > greatest(coalesce(s.seq,0),coalesce(p.seq,0)) AS confirmed
    FROM docs_rows r JOIN latest l USING(document_id,id)
    LEFT JOIN uncertain s ON s.document_id=r.document_id AND s.page_id=r.source_page_id
    LEFT JOIN uncertain p ON p.document_id=r.document_id AND p.page_id=r.page_id
)
UPDATE docs_rows r SET created_seq=k.first_seq,
    edited_seq=CASE WHEN k.confirmed THEN k.seq END,
    edited_property_id=CASE WHEN k.confirmed THEN k.property_id END
FROM known k WHERE r.document_id=k.document_id AND r.id=k.id;

-- 일반 행은 같은 트랜잭션에서 원본의 카운터를 늘린다. 복제는 새 원본과 모든 번호를 일괄 생성한다.
CREATE FUNCTION docs_assign_row_number() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    UPDATE docs_databases SET last_number=last_number+1
    WHERE document_id=NEW.document_id AND id=NEW.source_id RETURNING last_number INTO NEW.row_number;
    RETURN NEW;
END $$;
CREATE TRIGGER docs_row_number BEFORE INSERT ON docs_rows
    FOR EACH ROW WHEN (NEW.row_number IS NULL) EXECUTE FUNCTION docs_assign_row_number();
