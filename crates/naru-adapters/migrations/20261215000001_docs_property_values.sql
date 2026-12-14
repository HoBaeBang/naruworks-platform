-- 기존 제목 레코드와 ID는 그대로 유지한다. 제목 이름은 화면 언어에 따른다.
ALTER TABLE docs_properties
    DROP CONSTRAINT docs_properties_document_id_source_id_kind_key,
    DROP CONSTRAINT docs_properties_kind_check,
    ADD COLUMN name TEXT,
    ADD COLUMN position BIGINT GENERATED ALWAYS AS IDENTITY,
    ADD UNIQUE (document_id, source_id, id, kind),
    ADD CONSTRAINT docs_property_shape CHECK (
        (kind='title' AND name IS NULL) OR
        (kind IN ('text','number','checkbox') AND name IS NOT NULL AND
         char_length(btrim(name)) BETWEEN 1 AND 80 AND name !~ '[[:cntrl:]]')
    );
CREATE UNIQUE INDEX docs_one_title ON docs_properties(document_id, source_id) WHERE kind='title';
CREATE UNIQUE INDEX docs_property_names ON docs_properties(document_id, source_id, lower(name));
ALTER TABLE docs_rows ADD UNIQUE (document_id, source_id, id);

-- 값 없음은 레코드 부재다. 십진수는 입력한 자릿수를 보존하는 문자열로 보관한다.
CREATE TABLE docs_property_values (
    document_id UUID NOT NULL,
    source_id UUID NOT NULL,
    row_id UUID NOT NULL,
    property_id UUID NOT NULL,
    kind TEXT NOT NULL,
    value JSONB NOT NULL,
    PRIMARY KEY (document_id, row_id, property_id),
    FOREIGN KEY (document_id, source_id, row_id)
        REFERENCES docs_rows(document_id, source_id, id) ON DELETE CASCADE,
    FOREIGN KEY (document_id, source_id, property_id, kind)
        REFERENCES docs_properties(document_id, source_id, id, kind) ON DELETE CASCADE,
    CHECK (
        (kind='checkbox' AND jsonb_typeof(value)='boolean') OR
        (kind='text' AND jsonb_typeof(value)='string' AND char_length(value #>> '{}') BETWEEN 1 AND 2048) OR
        (kind='number' AND jsonb_typeof(value)='string' AND char_length(value #>> '{}')<=128
         AND value #>> '{}' ~ '^-?[0-9]+([.][0-9]+)?$')
    )
);
CREATE INDEX docs_values_by_property ON docs_property_values(document_id, source_id, property_id);
