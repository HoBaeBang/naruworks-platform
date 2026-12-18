-- 겹침으로 거절된 본문 요청의 지문만 남긴다. 미승인 원문은 사본에서만 보관한다.
CREATE TABLE docs_conflict_copies (
    document_id UUID NOT NULL REFERENCES docs_documents(id) ON DELETE CASCADE,
    actor_id UUID NOT NULL,
    session_id UUID NOT NULL,
    change_id UUID NOT NULL,
    share_created_at TIMESTAMPTZ,
    share_updated_at TIMESTAMPTZ,
    rejection_hash BYTEA NOT NULL CHECK (octet_length(rejection_hash) = 32),
    request_hash BYTEA CHECK (octet_length(request_hash) = 32),
    -- 영구 삭제된 사본은 같은 요청으로 다시 만들 수 없다.
    copy_id UUID UNIQUE REFERENCES docs_documents(id) ON DELETE SET NULL,
    PRIMARY KEY (document_id, actor_id, change_id)
);

-- 본문·블록·양식 등 모든 승인 경로가 문서 잠금 아래에서 같은 변경 ID 공간을 사용한다.
CREATE FUNCTION docs_guard_conflict_id() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF EXISTS (SELECT FROM docs_conflict_copies
               WHERE document_id=NEW.document_id AND actor_id=NEW.actor_id AND change_id=NEW.change_id) THEN
        RAISE EXCEPTION '이미 충돌로 거절한 변경입니다.'
            USING ERRCODE='23505', CONSTRAINT='docs_conflict_reserved';
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER docs_guard_conflict_id BEFORE INSERT ON docs_changes
    FOR EACH ROW EXECUTE FUNCTION docs_guard_conflict_id();
