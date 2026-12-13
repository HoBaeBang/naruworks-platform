-- 원본은 문서 단위로 격리하고 복제한 블록은 같은 파일을 참조한다.
CREATE TABLE docs_attachments (
    document_id UUID NOT NULL REFERENCES docs_documents(id) ON DELETE CASCADE,
    id UUID NOT NULL,
    object_key TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    mime TEXT NOT NULL,
    size_bytes BIGINT NOT NULL CHECK (size_bytes BETWEEN 1 AND 10485760),
    sha256 TEXT NOT NULL CHECK (sha256 ~ '^[a-f0-9]{64}$'),
    PRIMARY KEY (document_id,id)
);
CREATE TRIGGER release_docs_attachment AFTER DELETE ON docs_attachments
    FOR EACH ROW EXECUTE FUNCTION queue_docs_package_cleanup();

ALTER TABLE docs_blocks
    DROP CONSTRAINT docs_blocks_kind_check,
    ADD CONSTRAINT docs_blocks_kind_check CHECK (kind IN (
        'paragraph','heading1','heading2','heading3','heading4','bullet','quote',
        'numbered','checklist','toggle','callout','divider','table','code','math','mermaid','attachment'
    )),
    ADD COLUMN attachment_id UUID,
    ADD FOREIGN KEY (document_id,attachment_id) REFERENCES docs_attachments(document_id,id),
    ADD CONSTRAINT docs_blocks_attachment_shape CHECK (
      (kind='attachment' AND attachment_id IS NOT NULL AND body='' AND marks='[]'::jsonb)
      OR (kind<>'attachment' AND attachment_id IS NULL)
    );
CREATE INDEX docs_attachment_refs ON docs_blocks(document_id,attachment_id) WHERE attachment_id IS NOT NULL;
