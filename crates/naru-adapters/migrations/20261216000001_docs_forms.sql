-- 원본별 회원 폼. 게시 주소는 중지하면 폐기하고 복제·내보내기에서 제외한다.
CREATE TABLE docs_forms (
    document_id UUID NOT NULL,
    source_id UUID NOT NULL,
    version UUID NOT NULL DEFAULT gen_random_uuid(),
    publication UUID UNIQUE,
    definition JSONB NOT NULL CHECK (jsonb_typeof(definition) = 'object'),
    PRIMARY KEY(document_id, source_id),
    FOREIGN KEY(document_id,source_id) REFERENCES docs_databases(document_id,id) ON DELETE CASCADE
);
