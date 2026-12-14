-- 기존 속성, 기본값과 변경 이력은 다시 쓰지 않는다.
ALTER TABLE docs_properties DROP CONSTRAINT docs_property_shape,
    ADD CONSTRAINT docs_property_shape CHECK (
        (kind='title' AND name IS NULL) OR
        (kind IN ('text','number','checkbox','select','multiSelect','status') AND name IS NOT NULL AND
         char_length(btrim(name)) BETWEEN 1 AND 80 AND name !~ '[[:cntrl:]]')
    );

CREATE TABLE docs_property_options (
    document_id UUID NOT NULL,
    source_id UUID NOT NULL,
    property_id UUID NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('select','multiSelect','status')),
    id UUID NOT NULL,
    name TEXT NOT NULL CHECK (char_length(btrim(name)) BETWEEN 1 AND 80 AND name !~ '[[:cntrl:]]'),
    name_folded TEXT GENERATED ALWAYS AS (lower(btrim(name))) STORED,
    position INTEGER NOT NULL CHECK (position >= 0),
    stage TEXT,
    CHECK ((kind='status' AND stage IS NOT NULL AND stage IN ('todo','inProgress','done'))
        OR (kind<>'status' AND stage IS NULL)),
    PRIMARY KEY (document_id,id),
    UNIQUE (document_id,source_id,property_id,kind,id),
    CONSTRAINT docs_option_names UNIQUE (document_id,property_id,name_folded) DEFERRABLE,
    CONSTRAINT docs_option_positions UNIQUE (document_id,property_id,position) DEFERRABLE,
    FOREIGN KEY (document_id,source_id,property_id,kind)
        REFERENCES docs_properties(document_id,source_id,id,kind) ON DELETE CASCADE
);

-- 단독 옵션 삭제는 사용 중이면 거부한다. 속성 전체를 삭제할 때는 기존 확인 절차를 거친다.
CREATE TABLE docs_option_values (
    document_id UUID NOT NULL,
    source_id UUID NOT NULL,
    row_id UUID NOT NULL,
    property_id UUID NOT NULL,
    kind TEXT NOT NULL,
    option_id UUID NOT NULL,
    PRIMARY KEY (document_id,row_id,property_id,option_id),
    FOREIGN KEY (document_id,source_id,row_id)
        REFERENCES docs_rows(document_id,source_id,id) ON DELETE CASCADE,
    FOREIGN KEY (document_id,source_id,property_id,kind)
        REFERENCES docs_properties(document_id,source_id,id,kind) ON DELETE CASCADE,
    FOREIGN KEY (document_id,source_id,property_id,kind,option_id)
        REFERENCES docs_property_options(document_id,source_id,property_id,kind,id)
);
CREATE UNIQUE INDEX docs_option_single ON docs_option_values(document_id,row_id,property_id)
    WHERE kind IN ('select','status');
CREATE INDEX docs_option_references ON docs_option_values(document_id,source_id,property_id,option_id);
