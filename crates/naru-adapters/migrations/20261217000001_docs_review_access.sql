-- 보기 회원의 추가 권한은 공유 수명과 같다. 이전 공유와 사본은 기본 거부한다.
ALTER TABLE member_file_shares
    ADD COLUMN comment_allowed BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN suggestion_allowed BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN review_file_id UUID GENERATED ALWAYS AS
        (CASE WHEN comment_allowed OR suggestion_allowed THEN file_id END) STORED,
    ADD CONSTRAINT docs_review_viewer CHECK (
        NOT (comment_allowed OR suggestion_allowed) OR (role='view' AND download_allowed)
    ),
    ADD CONSTRAINT docs_review_document FOREIGN KEY (review_file_id)
        REFERENCES docs_documents(file_id) DEFERRABLE INITIALLY DEFERRED;
