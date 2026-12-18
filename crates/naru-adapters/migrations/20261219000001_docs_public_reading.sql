-- 공유 설정만 저장한다. 공개용 원문 사본은 만들지 않는다.
CREATE TABLE docs_public_reading (
    document_id UUID PRIMARY KEY REFERENCES docs_documents(id) ON DELETE CASCADE,
    version UUID NOT NULL,
    key_digest BYTEA UNIQUE,
    key_sealed BYTEA,
    approved_seq BIGINT,
    content_hash BYTEA,
    CHECK (num_nonnulls(key_digest,key_sealed,approved_seq,content_hash) IN (0,4)),
    CHECK (octet_length(key_digest)=32 AND octet_length(content_hash)=32 AND approved_seq>=0)
);

-- 제목 변경은 승인 순번을 올리지 않는다. 제목을 되돌려도 이전 주소가 살아나지 않게 한다.
CREATE FUNCTION docs_close_renamed_reading() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    UPDATE docs_public_reading l SET version=gen_random_uuid(),key_digest=NULL,
        key_sealed=NULL,approved_seq=NULL,content_hash=NULL
    FROM docs_documents d WHERE d.file_id=NEW.id AND l.document_id=d.id AND l.key_digest IS NOT NULL;
    RETURN NULL;
END $$;

CREATE TRIGGER docs_close_renamed_reading AFTER UPDATE OF name ON drive_items
    FOR EACH ROW WHEN (NEW.kind='file' AND OLD.name IS DISTINCT FROM NEW.name)
    EXECUTE FUNCTION docs_close_renamed_reading();
