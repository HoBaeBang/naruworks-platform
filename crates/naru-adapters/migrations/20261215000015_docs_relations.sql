ALTER TABLE docs_properties DROP CONSTRAINT docs_property_shape,
    ADD CONSTRAINT docs_property_shape CHECK (
        (kind='title' AND name IS NULL) OR
        (kind IN ('text','number','checkbox','select','multiSelect','status',
                  'date','dateRange','url','email','phone','assignee','file','relation','location','place',
                  'autoNumber','createdBy','createdAt','editedBy','editedAt') AND name IS NOT NULL AND
         char_length(btrim(name)) BETWEEN 1 AND 80 AND name !~ '[[:cntrl:]]')
    );

-- 양쪽이 정확히 서로를 참조하는 한 쌍이어야 한다. 생성은 한 문장으로, 삭제는 연쇄 처리한다.
ALTER TABLE docs_properties
    ADD COLUMN target_id UUID,
    ADD COLUMN inverse_id UUID,
    ADD CONSTRAINT docs_relation_pair CHECK (
        (kind='relation' AND target_id IS NOT NULL AND inverse_id IS NOT NULL
         AND source_id<>target_id AND id<>inverse_id)
        OR (kind<>'relation' AND target_id IS NULL AND inverse_id IS NULL)
    ),
    ADD UNIQUE(document_id,source_id,id,target_id,inverse_id),
    ADD FOREIGN KEY(document_id,target_id,inverse_id,source_id,id)
      REFERENCES docs_properties(document_id,source_id,id,target_id,inverse_id) ON DELETE CASCADE;

-- 속성 ID 순으로 방향을 정해 어느 쪽에서 편집해도 같은 행 연결을 쓴다.
CREATE TABLE docs_relation_edges (
    document_id UUID NOT NULL,
    source_id UUID NOT NULL,
    property_id UUID NOT NULL,
    row_id UUID NOT NULL,
    target_id UUID NOT NULL,
    inverse_id UUID NOT NULL,
    related_id UUID NOT NULL,
    CHECK (property_id < inverse_id),
    PRIMARY KEY(document_id,property_id,row_id,related_id),
    FOREIGN KEY(document_id,source_id,property_id,target_id,inverse_id)
      REFERENCES docs_properties(document_id,source_id,id,target_id,inverse_id) ON DELETE CASCADE,
    FOREIGN KEY(document_id,source_id,row_id)
      REFERENCES docs_rows(document_id,source_id,id) ON DELETE CASCADE,
    FOREIGN KEY(document_id,target_id,related_id)
      REFERENCES docs_rows(document_id,source_id,id) ON DELETE CASCADE
);
CREATE INDEX docs_relation_reverse ON docs_relation_edges(document_id,inverse_id,related_id);
CREATE VIEW docs_relation_values AS
    SELECT document_id,property_id,row_id,related_id FROM docs_relation_edges
    UNION ALL
    SELECT document_id,inverse_id,related_id,row_id FROM docs_relation_edges;
