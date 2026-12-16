CREATE TABLE docs_row_templates (
    document_id UUID NOT NULL,
    source_id UUID NOT NULL,
    id UUID NOT NULL DEFAULT gen_random_uuid(),
    name TEXT NOT NULL CHECK (char_length(btrim(name)) BETWEEN 1 AND 80 AND name !~ '[[:cntrl:]]'),
    title TEXT NOT NULL CHECK (char_length(btrim(title)) BETWEEN 1 AND 200 AND title !~ '[[:cntrl:]]'),
    body TEXT NOT NULL CHECK (char_length(body) <= 8192),
    defined_seq BIGINT NOT NULL,
    PRIMARY KEY (document_id,source_id,id),
    FOREIGN KEY (document_id,source_id) REFERENCES docs_databases(document_id,id) ON DELETE CASCADE,
    FOREIGN KEY (document_id,defined_seq) REFERENCES docs_changes(document_id,seq) DEFERRABLE INITIALLY DEFERRED
);
CREATE UNIQUE INDEX docs_row_template_names ON docs_row_templates(document_id,source_id,lower(name));

-- 사용 중인 열·선택지는 기본값을 먼저 해제해야 삭제할 수 있다.
CREATE TABLE docs_row_template_fields (
    document_id UUID NOT NULL,
    source_id UUID NOT NULL,
    template_id UUID NOT NULL,
    property_id UUID NOT NULL,
    kind TEXT NOT NULL,
    argument TEXT NOT NULL,
    option_id UUID,
    PRIMARY KEY (document_id,source_id,template_id,property_id),
    CHECK ((kind IN ('status','select') AND option_id IS NOT NULL AND argument='')
        OR (kind IN ('checkbox','number','text','date','dateRange') AND option_id IS NULL
            AND char_length(argument) BETWEEN 1 AND 2048)),
    FOREIGN KEY (document_id,source_id,template_id)
        REFERENCES docs_row_templates(document_id,source_id,id) ON DELETE CASCADE,
    CONSTRAINT docs_row_template_field FOREIGN KEY (document_id,source_id,property_id,kind)
        REFERENCES docs_properties(document_id,source_id,id,kind),
    CONSTRAINT docs_row_template_option FOREIGN KEY (document_id,source_id,property_id,kind,option_id)
        REFERENCES docs_property_options(document_id,source_id,property_id,kind,id)
);
