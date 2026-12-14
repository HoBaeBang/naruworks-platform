-- 루트는 기존 문서 자체다. 기존 블록과 변경 기록은 모두 NULL(루트)로 남긴다.
CREATE TABLE docs_pages (
    document_id UUID NOT NULL REFERENCES docs_documents(id) ON DELETE CASCADE,
    id UUID NOT NULL UNIQUE,
    parent_id UUID,
    position INTEGER NOT NULL CHECK (position >= 0),
    title TEXT NOT NULL CHECK (char_length(btrim(title)) BETWEEN 1 AND 200),
    PRIMARY KEY (document_id, id),
    CHECK (id <> document_id AND id <> parent_id),
    FOREIGN KEY (document_id, parent_id) REFERENCES docs_pages(document_id,id),
    UNIQUE NULLS NOT DISTINCT (document_id,parent_id,position) DEFERRABLE INITIALLY DEFERRED
);
ALTER TABLE docs_blocks
    ADD COLUMN page_id UUID,
    ADD FOREIGN KEY (document_id,page_id) REFERENCES docs_pages(document_id,id),
    DROP CONSTRAINT docs_blocks_document_id_position_key,
    ADD CONSTRAINT docs_blocks_document_id_position_key
        UNIQUE NULLS NOT DISTINCT (document_id,page_id,position) DEFERRABLE INITIALLY IMMEDIATE;
ALTER TABLE docs_changes ADD COLUMN page_id UUID;
ALTER TABLE docs_edit_history ADD COLUMN page_id UUID;
CREATE INDEX docs_history_page ON docs_edit_history(document_id,page_id,seq);
