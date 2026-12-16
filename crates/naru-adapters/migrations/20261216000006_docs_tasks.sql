-- 행에서 상위 작업 또는 선행 작업으로 향한다. 일정 기준이 없는 선행도 허용한다.
CREATE TABLE docs_task_links (
    document_id UUID NOT NULL,
    source_id UUID NOT NULL,
    row_id UUID NOT NULL,
    related_id UUID NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('parent', 'predecessor')),
    date_by UUID,
    date_kind TEXT,
    CHECK (row_id <> related_id),
    CHECK ((date_by IS NULL AND date_kind IS NULL) OR
           (kind='predecessor' AND date_by IS NOT NULL AND date_kind IS NOT NULL
            AND date_kind IN ('date','dateRange'))),
    PRIMARY KEY (document_id,row_id,kind,related_id),
    FOREIGN KEY (document_id,source_id,row_id)
        REFERENCES docs_rows(document_id,source_id,id) ON DELETE CASCADE,
    FOREIGN KEY (document_id,source_id,related_id)
        REFERENCES docs_rows(document_id,source_id,id) ON DELETE CASCADE,
    FOREIGN KEY (document_id,source_id,date_by,date_kind)
        REFERENCES docs_properties(document_id,source_id,id,kind) ON DELETE CASCADE
);
CREATE UNIQUE INDEX docs_one_parent ON docs_task_links(document_id,row_id) WHERE kind='parent';
CREATE INDEX docs_task_successors ON docs_task_links(document_id,source_id,date_by,related_id);
