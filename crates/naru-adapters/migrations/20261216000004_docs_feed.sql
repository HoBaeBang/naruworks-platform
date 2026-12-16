ALTER TABLE docs_views
    DROP CONSTRAINT docs_views_kind_check,
    ADD CONSTRAINT docs_views_kind_check CHECK (
        kind IN ('table','list','gallery','board','calendar','timeline','bar','line','donut','number','dashboard','map','feed')
    );

-- 반응은 보기가 아닌 원본 행에 속한다. 같은 회원은 종류별로 한 번만 반응한다.
CREATE TABLE docs_row_reactions (
    document_id UUID NOT NULL,
    source_id UUID NOT NULL,
    row_id UUID NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('like','heart','celebrate')),
    member_id UUID NOT NULL REFERENCES members(id) ON DELETE CASCADE,
    PRIMARY KEY (document_id,row_id,kind,member_id),
    FOREIGN KEY (document_id,source_id,row_id)
        REFERENCES docs_rows(document_id,source_id,id) ON DELETE CASCADE
);
CREATE INDEX docs_row_reactions_member ON docs_row_reactions(member_id);
