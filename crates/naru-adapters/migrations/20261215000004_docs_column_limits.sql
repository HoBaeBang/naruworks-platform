-- 공유를 해제해도 회원별 제한을 유지한다. 이 테이블에는 접근을 허용하는 행이 없다.
CREATE TABLE docs_column_limits (
    document_id UUID NOT NULL,
    source_id UUID NOT NULL,
    property_id UUID NOT NULL,
    kind TEXT NOT NULL CHECK (kind <> 'title'),
    member_id UUID NOT NULL REFERENCES members(id) ON DELETE CASCADE,
    mode TEXT NOT NULL CHECK (mode IN ('readOnly', 'hidden')),
    changed_seq BIGINT NOT NULL CHECK (changed_seq > 0),
    PRIMARY KEY (document_id, member_id, source_id, property_id),
    FOREIGN KEY (document_id, source_id, property_id, kind)
        REFERENCES docs_properties(document_id, source_id, id, kind) ON DELETE CASCADE
);
CREATE INDEX docs_column_limits_property ON docs_column_limits(document_id, source_id, property_id);
