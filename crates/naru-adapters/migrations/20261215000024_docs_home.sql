-- NULL 요청은 최초 이용이다. 문서가 사라져도 같은 요청으로 새 문서를 만들 수 없다.
CREATE TABLE docs_starts (
    member_id UUID NOT NULL REFERENCES members(id) ON DELETE CASCADE,
    copy_id UUID,
    document_id UUID REFERENCES docs_documents(id) ON DELETE SET NULL,
    UNIQUE NULLS NOT DISTINCT (member_id,copy_id)
);
CREATE INDEX docs_starts_document ON docs_starts(document_id);

CREATE TABLE docs_visits (
    member_id UUID NOT NULL REFERENCES members(id) ON DELETE CASCADE,
    document_id UUID NOT NULL REFERENCES docs_documents(id) ON DELETE CASCADE,
    opened_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    favorite BOOLEAN NOT NULL DEFAULT false,
    PRIMARY KEY(member_id,document_id)
);
CREATE INDEX docs_visits_document ON docs_visits(document_id);
CREATE INDEX docs_visits_recent ON docs_visits(member_id,opened_at DESC);

-- 열기 시각을 기록하기 전의 문서는 수정일로 정렬한다. 공유 수신만으로 열람 이력을 만들지 않는다.
INSERT INTO docs_visits(member_id,document_id,opened_at)
SELECT i.owner_id,d.id,i.updated_at FROM docs_documents d JOIN drive_items i ON i.id=d.file_id;

INSERT INTO docs_starts(member_id)
SELECT member_id FROM docs_storage_folders
UNION SELECT member_id FROM docs_visits
UNION SELECT m.id FROM docs_changes c JOIN members m ON m.id=c.actor_id;

-- 생성 경로와 무관하게 소유자의 최초 이용과 최근 문서를 같은 트랜잭션에 남긴다.
CREATE FUNCTION docs_record_creation() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE owner UUID;
BEGIN
    SELECT owner_id INTO owner FROM drive_items WHERE id=NEW.file_id;
    INSERT INTO docs_starts(member_id) VALUES(owner) ON CONFLICT DO NOTHING;
    INSERT INTO docs_visits(member_id,document_id) VALUES(owner,NEW.id);
    RETURN NEW;
END $$;
CREATE TRIGGER docs_created AFTER INSERT ON docs_documents
    FOR EACH ROW EXECUTE FUNCTION docs_record_creation();
