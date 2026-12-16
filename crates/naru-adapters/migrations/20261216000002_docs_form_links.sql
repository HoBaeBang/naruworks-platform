-- 회원 게시와 구분한다. 비회원 키의 원문은 저장하지 않는다.
ALTER TABLE docs_forms
    ADD COLUMN link_version UUID NOT NULL DEFAULT gen_random_uuid(),
    ADD COLUMN link_digest BYTEA UNIQUE,
    ADD COLUMN link_sealed BYTEA,
    ADD CONSTRAINT docs_form_link_shape CHECK (
        (link_digest IS NULL AND link_sealed IS NULL) OR
        (publication IS NOT NULL AND link_digest IS NOT NULL AND octet_length(link_digest)=32
          AND link_sealed IS NOT NULL)
    );

-- 회원 ID를 대입하지 않는 비회원 폼 응답만 NULL을 허용한다.
ALTER TABLE docs_changes
    ALTER COLUMN actor_id DROP NOT NULL,
    ADD CONSTRAINT docs_anonymous_form_only CHECK (
        actor_id IS NOT NULL OR
        (page_id IS NOT NULL AND block_operation IS NOT NULL AND
         (block_operation::jsonb @> '{"action":"database","anonymous":true}') IS TRUE)
    );
CREATE UNIQUE INDEX docs_anonymous_form_retry ON docs_changes(document_id, page_id, change_id)
    WHERE actor_id IS NULL;
CREATE INDEX docs_anonymous_form_recent ON docs_changes(document_id, page_id, created_at)
    WHERE actor_id IS NULL;
