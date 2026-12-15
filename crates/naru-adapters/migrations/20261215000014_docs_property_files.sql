ALTER TABLE docs_properties DROP CONSTRAINT docs_property_shape,
    ADD CONSTRAINT docs_property_shape CHECK (
        (kind='title' AND name IS NULL) OR
        (kind IN ('text','number','checkbox','select','multiSelect','status',
                  'date','dateRange','url','email','phone','assignee','file','location','place',
                  'autoNumber','createdBy','createdAt','editedBy','editedAt') AND name IS NOT NULL AND
         char_length(btrim(name)) BETWEEN 1 AND 80 AND name !~ '[[:cntrl:]]')
    );

-- 원본 바이트는 본문 첨부와 같은 저장소에 두고 셀마다 현재 참조 하나만 유지한다.
CREATE TABLE docs_property_files (
    document_id UUID NOT NULL,
    source_id UUID NOT NULL,
    row_id UUID NOT NULL,
    property_id UUID NOT NULL,
    kind TEXT NOT NULL DEFAULT 'file' CHECK (kind='file'),
    attachment_id UUID NOT NULL,
    PRIMARY KEY (document_id, row_id, property_id),
    FOREIGN KEY (document_id, source_id, row_id)
        REFERENCES docs_rows(document_id, source_id, id) ON DELETE CASCADE,
    FOREIGN KEY (document_id, source_id, property_id, kind)
        REFERENCES docs_properties(document_id, source_id, id, kind) ON DELETE CASCADE,
    FOREIGN KEY (document_id, attachment_id)
        REFERENCES docs_attachments(document_id, id)
);
CREATE INDEX docs_property_files_attachment ON docs_property_files(document_id,attachment_id);
CREATE INDEX docs_property_files_property ON docs_property_files(document_id,source_id,property_id);
