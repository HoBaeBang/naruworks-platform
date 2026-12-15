ALTER TABLE docs_properties DROP CONSTRAINT docs_property_shape,
    ADD CONSTRAINT docs_property_shape CHECK (
        (kind='title' AND name IS NULL) OR
        (kind IN ('text','number','checkbox','select','multiSelect','status',
                  'date','dateRange','url','email','phone','assignee','file','relation','formula','rollup','location','place',
                  'autoNumber','createdBy','createdAt','editedBy','editedAt') AND name IS NOT NULL AND
         char_length(btrim(name)) BETWEEN 1 AND 80 AND name !~ '[[:cntrl:]]')
    );

-- 참조가 삭제된 뒤에도 원래 ID를 유지한다. 이름이 같은 새 열에는 자동 연결하지 않는다.
ALTER TABLE docs_properties
    ADD COLUMN expression TEXT,
    ADD COLUMN input_ids UUID[],
    ADD CONSTRAINT docs_calculation_shape CHECK (
      (kind IN ('formula','rollup') AND expression IS NOT NULL AND char_length(expression) BETWEEN 1 AND 512
       AND input_ids IS NOT NULL AND cardinality(input_ids)<=16 AND array_position(input_ids,NULL) IS NULL)
      OR (kind NOT IN ('formula','rollup') AND expression IS NULL AND input_ids IS NULL)
    );
CREATE INDEX docs_computed_properties ON docs_properties(document_id) WHERE kind IN ('formula','rollup');

-- 결과는 사용자 입력·수정자와 분리한다. 빈 문자열은 숫자 없음, #으로 시작하는 문자열은 오류다.
CREATE TABLE docs_calculated_values (
    document_id UUID NOT NULL,
    source_id UUID NOT NULL,
    property_id UUID NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('formula','rollup')),
    row_id UUID NOT NULL,
    fingerprint BYTEA NOT NULL CHECK (octet_length(fingerprint)=32),
    result TEXT NOT NULL,
    PRIMARY KEY(document_id,property_id,row_id),
    FOREIGN KEY(document_id,source_id,property_id,kind)
      REFERENCES docs_properties(document_id,source_id,id,kind) ON DELETE CASCADE,
    FOREIGN KEY(document_id,source_id,row_id)
      REFERENCES docs_rows(document_id,source_id,id) ON DELETE CASCADE
);
