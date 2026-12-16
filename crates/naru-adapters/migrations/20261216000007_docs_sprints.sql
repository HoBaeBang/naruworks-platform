CREATE TABLE docs_sprints (
    document_id UUID NOT NULL,
    source_id UUID NOT NULL,
    id UUID NOT NULL DEFAULT gen_random_uuid(),
    name TEXT NOT NULL CHECK (char_length(btrim(name)) BETWEEN 1 AND 80 AND name !~ '[[:cntrl:]]'),
    starts_on DATE NOT NULL,
    ends_on DATE NOT NULL,
    state TEXT NOT NULL DEFAULT 'planned' CHECK (state IN ('planned','active','closed')),
    CHECK (starts_on <= ends_on AND starts_on >= DATE '0001-01-01' AND ends_on <= DATE '9999-12-31'),
    PRIMARY KEY (document_id,source_id,id),
    FOREIGN KEY (document_id,source_id) REFERENCES docs_databases(document_id,id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX docs_sprint_names ON docs_sprints(document_id,source_id,lower(name));
CREATE UNIQUE INDEX docs_active_sprint ON docs_sprints(document_id,source_id) WHERE state='active';

-- 배정하지 않은 행은 별도 레코드가 없다. 스프린트 삭제로 배정을 일괄 해제하지 않는다.
CREATE TABLE docs_sprint_rows (
    document_id UUID NOT NULL,
    source_id UUID NOT NULL,
    row_id UUID NOT NULL,
    sprint_id UUID NOT NULL,
    PRIMARY KEY (document_id,row_id),
    FOREIGN KEY (document_id,source_id,row_id) REFERENCES docs_rows(document_id,source_id,id) ON DELETE CASCADE,
    FOREIGN KEY (document_id,source_id,sprint_id) REFERENCES docs_sprints(document_id,source_id,id)
);
CREATE INDEX docs_sprint_membership ON docs_sprint_rows(document_id,source_id,sprint_id);
CREATE INDEX docs_my_tasks ON docs_assignees(document_id,member_id);
