-- 감사 행이 참조하는 회원은 비식별화한 뒤 다시 로그인하거나 만료 처리하지 않는다.
ALTER TABLE members ADD COLUMN purged_at TIMESTAMPTZ;
ALTER TABLE members ADD CONSTRAINT purged_members_are_withdrawn
    CHECK (purged_at IS NULL OR withdrawn_at IS NOT NULL);
CREATE INDEX members_expiry ON members(withdrawn_at, id)
    WHERE withdrawn_at IS NOT NULL AND purged_at IS NULL;
CREATE INDEX drive_items_expiry ON drive_items(trashed_at, id) WHERE trashed_at IS NOT NULL;
CREATE INDEX drive_items_children ON drive_items(parent_id) WHERE parent_id IS NOT NULL;
CREATE INDEX audit_actor ON admin_audit_logs(actor_id);

-- 삭제한 엔터티와 독립해 보존한다. 문서 복원본과 첨부는 기존 전용 큐를 유지한다.
CREATE TABLE expiry_object_cleanup (
    object_key TEXT PRIMARY KEY,
    due_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    retry_at TIMESTAMPTZ
);
CREATE INDEX expiry_object_due ON expiry_object_cleanup(due_at);
ALTER TABLE docs_package_cleanup ADD COLUMN retry_at TIMESTAMPTZ;
CREATE INDEX docs_package_due ON docs_package_cleanup(due_at);

-- 일반 파일의 잘못된 경로가 전용 큐에 들어가는 것을 방지한다.
CREATE OR REPLACE FUNCTION queue_docs_package_cleanup() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_TABLE_NAME = 'docs_attachments' THEN
        IF OLD.object_key <> 'docs-packages/' || OLD.document_id || '/attachments/' || OLD.id THEN
            RETURN OLD;
        END IF;
    ELSIF OLD.object_key NOT LIKE 'docs-packages/%/' || OLD.id || '.naru-meta.zip' THEN
        RETURN OLD;
    END IF;
    INSERT INTO docs_package_cleanup(object_key,due_at) VALUES(OLD.object_key,now())
        ON CONFLICT DO NOTHING;
    RETURN OLD;
END;
$$;
