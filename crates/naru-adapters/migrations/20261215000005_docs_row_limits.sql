-- 행 제한은 공유 허가와 독립적으로 남고, 행을 삭제하면 함께 사라진다.
CREATE TABLE docs_row_limits (
    document_id UUID NOT NULL,
    source_id UUID NOT NULL,
    row_id UUID NOT NULL,
    member_id UUID NOT NULL REFERENCES members(id) ON DELETE CASCADE,
    mode TEXT NOT NULL CHECK (mode IN ('readOnly', 'hidden')),
    changed_seq BIGINT NOT NULL CHECK (changed_seq > 0),
    PRIMARY KEY (document_id, member_id, source_id, row_id),
    FOREIGN KEY (document_id, source_id, row_id)
        REFERENCES docs_rows(document_id, source_id, id) ON DELETE CASCADE
);
CREATE INDEX docs_row_limits_row ON docs_row_limits(document_id, source_id, row_id);
