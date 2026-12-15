-- 같은 문서의 원본 두 개를 단방향으로 연결한다. 행과 값은 대상 원본에만 둔다.
CREATE TABLE docs_database_links (
    document_id UUID NOT NULL,
    host_id UUID NOT NULL,
    target_id UUID NOT NULL,
    position BIGINT GENERATED ALWAYS AS IDENTITY,
    PRIMARY KEY (document_id, host_id, target_id),
    CHECK (host_id <> target_id),
    FOREIGN KEY (document_id, host_id) REFERENCES docs_databases(document_id, id) ON DELETE CASCADE,
    FOREIGN KEY (document_id, target_id) REFERENCES docs_databases(document_id, id) ON DELETE CASCADE
);
CREATE INDEX docs_database_links_target ON docs_database_links(document_id, target_id);
