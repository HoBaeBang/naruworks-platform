-- 기존 블록은 모두 최상위에 둔다. 한 트랜잭션에서 부모 삭제와 자식 승격을 함께 처리한다.
ALTER TABLE docs_blocks
    ADD COLUMN parent_id UUID,
    ADD CONSTRAINT docs_blocks_parent_fk FOREIGN KEY (document_id, parent_id)
        REFERENCES docs_blocks(document_id, id) DEFERRABLE INITIALLY DEFERRED,
    ADD CONSTRAINT docs_blocks_not_own_parent CHECK (parent_id <> id);
CREATE INDEX docs_blocks_parent ON docs_blocks(document_id, parent_id);
