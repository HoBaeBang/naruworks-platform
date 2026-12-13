-- 기존 문단과 승인 순번을 보존한다. 순서 변경은 한 SQL 문장 단위로 유일성을 검사한다.
ALTER TABLE docs_blocks
    ADD COLUMN kind TEXT NOT NULL DEFAULT 'paragraph'
        CHECK (kind IN ('paragraph','heading1','heading2','heading3','heading4','quote','bullet')),
    DROP CONSTRAINT docs_blocks_document_id_position_key,
    ADD CONSTRAINT docs_blocks_document_id_position_key UNIQUE(document_id,position) DEFERRABLE INITIALLY IMMEDIATE;
ALTER TABLE docs_documents ADD COLUMN structure_seq BIGINT NOT NULL DEFAULT 0
    CHECK (structure_seq BETWEEN 0 AND head_seq);
ALTER TABLE docs_changes ADD COLUMN block_operation TEXT, ADD COLUMN created_block_id UUID;
