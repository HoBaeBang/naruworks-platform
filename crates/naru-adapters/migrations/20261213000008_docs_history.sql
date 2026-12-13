-- 마지막 편집 세션에서 연속으로 승인된 변경의 되돌리기 자료만 보관한다.
CREATE TABLE docs_edit_history (
    document_id UUID NOT NULL,
    seq BIGINT NOT NULL,
    session_id UUID NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    undone BOOLEAN NOT NULL DEFAULT false,
    before_blocks JSONB NOT NULL,
    after_blocks JSONB NOT NULL,
    PRIMARY KEY (document_id,seq),
    FOREIGN KEY (document_id,seq) REFERENCES docs_changes(document_id,seq) ON DELETE CASCADE
);
CREATE INDEX docs_edit_history_session ON docs_edit_history(session_id);
