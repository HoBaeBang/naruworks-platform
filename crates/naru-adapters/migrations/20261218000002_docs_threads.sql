-- 댓글 활동은 본문·행 편집 순번과 분리한다. ZIP의 최신성은 양쪽 버전을 모두 검사한다.
ALTER TABLE docs_documents ADD COLUMN thread_seq BIGINT NOT NULL DEFAULT 0 CHECK (thread_seq >= 0);
ALTER TABLE docs_packages ADD COLUMN thread_seq BIGINT NOT NULL DEFAULT 0 CHECK (thread_seq >= 0);

-- page_id가 NULL인 스레드는 문서 루트에 속한다. 피드는 같은 행의 페이지 ID를 쓴다.
CREATE TABLE docs_threads (
    document_id UUID NOT NULL REFERENCES docs_documents(id) ON DELETE CASCADE,
    id UUID NOT NULL,
    page_id UUID,
    version BIGINT NOT NULL DEFAULT 1 CHECK (version > 0),
    resolved BOOLEAN NOT NULL DEFAULT FALSE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (document_id,id),
    FOREIGN KEY (document_id,page_id) REFERENCES docs_pages(document_id,id) ON DELETE CASCADE
);
CREATE INDEX docs_threads_page ON docs_threads(document_id,page_id,created_at);

-- 첫 글의 ID는 스레드 ID와 같다. 답글에는 독립된 ID를 부여한다.
CREATE TABLE docs_thread_comments (
    document_id UUID NOT NULL,
    thread_id UUID NOT NULL,
    id UUID NOT NULL,
    author_id UUID REFERENCES members(id) ON DELETE SET NULL,
    body TEXT NOT NULL CHECK (char_length(btrim(body)) BETWEEN 1 AND 2000),
    created_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (document_id,id),
    FOREIGN KEY (document_id,thread_id) REFERENCES docs_threads(document_id,id) ON DELETE CASCADE
);
CREATE INDEX docs_thread_entries ON docs_thread_comments(document_id,thread_id,created_at);

CREATE TABLE docs_thread_reactions (
    document_id UUID NOT NULL,
    comment_id UUID NOT NULL,
    member_id UUID NOT NULL REFERENCES members(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('like','heart','celebrate')),
    PRIMARY KEY (document_id,comment_id,member_id,kind),
    FOREIGN KEY (document_id,comment_id) REFERENCES docs_thread_comments(document_id,id) ON DELETE CASCADE
);

CREATE TABLE docs_thread_changes (
    document_id UUID NOT NULL REFERENCES docs_documents(id) ON DELETE CASCADE,
    member_id UUID NOT NULL REFERENCES members(id) ON DELETE CASCADE,
    change_id UUID NOT NULL,
    fingerprint BYTEA NOT NULL CHECK(octet_length(fingerprint)=32),
    PRIMARY KEY (document_id,member_id,change_id)
);

-- 회원을 직접 삭제할 때와 감사용 행만 남길 때 모두 대상 문서를 먼저 잠그고 익명화한다.
CREATE INDEX docs_thread_authors ON docs_thread_comments(author_id,document_id);
CREATE INDEX docs_thread_reactors ON docs_thread_reactions(member_id,document_id);
CREATE INDEX docs_thread_actors ON docs_thread_changes(member_id);
CREATE FUNCTION docs_forget_thread_member() RETURNS TRIGGER LANGUAGE plpgsql AS $$
DECLARE
    affected UUID;
BEGIN
    IF TG_OP='UPDATE' AND (OLD.purged_at IS NOT NULL OR NEW.purged_at IS NULL) THEN
        RETURN NEW;
    END IF;
    FOR affected IN
        SELECT d.id FROM docs_documents d WHERE d.id IN (
            SELECT document_id FROM docs_thread_comments WHERE author_id=OLD.id
            UNION SELECT document_id FROM docs_thread_reactions WHERE member_id=OLD.id
        ) ORDER BY d.id FOR UPDATE OF d
    LOOP
        UPDATE docs_documents SET thread_seq=thread_seq+1 WHERE id=affected;
    END LOOP;
    UPDATE docs_thread_comments SET author_id=NULL WHERE author_id=OLD.id;
    DELETE FROM docs_thread_reactions WHERE member_id=OLD.id;
    DELETE FROM docs_thread_changes WHERE member_id=OLD.id;
    IF TG_OP='DELETE' THEN RETURN OLD; END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER docs_forget_thread_member
BEFORE DELETE OR UPDATE OF purged_at ON members
FOR EACH ROW EXECUTE FUNCTION docs_forget_thread_member();
