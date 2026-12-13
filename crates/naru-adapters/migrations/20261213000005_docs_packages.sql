-- 본문 승인과 복원 파일 발행은 별개의 단계다. 제목만 바뀌어도 다시 발행한다.
ALTER TABLE docs_documents ADD COLUMN package_attempt_at TIMESTAMPTZ;
CREATE TABLE docs_packages (
    revision_id UUID PRIMARY KEY REFERENCES file_revisions(id) ON DELETE CASCADE,
    document_id UUID NOT NULL REFERENCES docs_documents(id) ON DELETE CASCADE,
    snapshot_seq BIGINT NOT NULL CHECK (snapshot_seq >= 0),
    title TEXT NOT NULL
);
CREATE INDEX docs_packages_document ON docs_packages(document_id, snapshot_seq);

-- 게시 도중 종료된 임시 파일과 보관 기간이 끝난 버전의 정리를 재시도한다.
CREATE TABLE docs_package_cleanup (
    object_key TEXT PRIMARY KEY,
    due_at TIMESTAMPTZ NOT NULL
);
CREATE FUNCTION queue_docs_package_cleanup() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF OLD.object_key LIKE 'docs-packages/%' THEN
        INSERT INTO docs_package_cleanup(object_key,due_at) VALUES (OLD.object_key,now())
            ON CONFLICT (object_key) DO NOTHING;
    END IF;
    RETURN OLD;
END;
$$;
CREATE TRIGGER release_docs_package AFTER DELETE ON file_revisions
    FOR EACH ROW EXECUTE FUNCTION queue_docs_package_cleanup();
