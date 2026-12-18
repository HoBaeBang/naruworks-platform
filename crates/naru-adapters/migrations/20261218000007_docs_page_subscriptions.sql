-- 회원의 기기들이 공유하는 개인 설정이다. 루트 페이지는 댓글과 같이 NULL이다.
CREATE TABLE docs_page_subscriptions (
    document_id UUID NOT NULL REFERENCES docs_documents(id) ON DELETE CASCADE,
    page_id UUID,
    member_id UUID NOT NULL REFERENCES members(id) ON DELETE CASCADE,
    version UUID NOT NULL DEFAULT gen_random_uuid(),
    enabled BOOLEAN NOT NULL,
    PRIMARY KEY (document_id,version),
    UNIQUE NULLS NOT DISTINCT (document_id,page_id,member_id),
    FOREIGN KEY (document_id,page_id) REFERENCES docs_pages(document_id,id) ON DELETE CASCADE
);
CREATE INDEX docs_member_subscriptions ON docs_page_subscriptions(document_id,member_id) WHERE enabled;

-- 알림은 원문·작성자 정보를 복사하지 않는다. 개인 설정 버전이 바뀌면 이전 수신분도 폐기한다.
CREATE TABLE docs_comment_notifications (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    document_id UUID NOT NULL,
    subscription UUID NOT NULL,
    comment_id UUID NOT NULL,
    read_at TIMESTAMPTZ,
    UNIQUE(document_id,subscription,comment_id),
    FOREIGN KEY (document_id,subscription) REFERENCES docs_page_subscriptions(document_id,version) ON DELETE CASCADE,
    FOREIGN KEY (document_id,comment_id) REFERENCES docs_thread_comments(document_id,id) ON DELETE CASCADE
);
CREATE INDEX docs_comment_targets ON docs_comment_notifications(document_id,comment_id);

-- 해제 후 재구독과 회수 후 재공유 모두 새 버전으로 시작한다. 이전 기기의 변경은 다시 적용하지 않는다.
CREATE FUNCTION docs_clear_subscription() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM docs_comment_notifications WHERE document_id=OLD.document_id AND subscription=OLD.version;
    RETURN NEW;
END $$;
CREATE TRIGGER docs_clear_subscription BEFORE UPDATE OF version ON docs_page_subscriptions
    FOR EACH ROW WHEN (OLD.version IS DISTINCT FROM NEW.version) EXECUTE FUNCTION docs_clear_subscription();

CREATE FUNCTION docs_revoke_subscriptions() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='DELETE' OR NOT (NEW.role='edit' OR NEW.download_allowed) OR NEW.created_at IS DISTINCT FROM OLD.created_at THEN
        UPDATE docs_page_subscriptions SET enabled=false,version=gen_random_uuid()
        WHERE member_id=OLD.grantee_member_id AND document_id=(SELECT id FROM docs_documents WHERE file_id=OLD.file_id);
    END IF;
    RETURN NULL;
END $$;
CREATE TRIGGER docs_revoke_subscriptions AFTER UPDATE OR DELETE ON member_file_shares
    FOR EACH ROW EXECUTE FUNCTION docs_revoke_subscriptions();

-- 직접 접근 권한과 상위 경로를 전달과 읽음·집계에서 똑같이 확인한다. 속성은 추가로 댓글 정책을 거친다.
CREATE VIEW docs_active_subscriptions AS
SELECT s.document_id,s.page_id,s.member_id,s.version,i.id AS file_id,i.owner_id,d.head_seq
FROM docs_page_subscriptions s
JOIN docs_documents d ON d.id=s.document_id
JOIN drive_items i ON i.id=d.file_id AND i.trashed_at IS NULL
JOIN members m ON m.id=s.member_id AND NOT m.suspended AND m.withdrawn_at IS NULL AND m.purged_at IS NULL
JOIN members o ON o.id=i.owner_id AND NOT o.suspended AND o.withdrawn_at IS NULL AND o.purged_at IS NULL
WHERE s.enabled AND (i.owner_id=s.member_id OR EXISTS(
    SELECT 1 FROM member_file_shares a WHERE a.file_id=i.id AND a.grantee_member_id=s.member_id
        AND (a.role='edit' OR a.download_allowed)))
AND (s.page_id IS NULL OR NOT EXISTS (
    WITH RECURSIVE path(id,parent_id,state) AS (
        SELECT id,parent_id,state FROM docs_pages WHERE document_id=s.document_id AND id=s.page_id
        UNION
        SELECT p.id,p.parent_id,p.state FROM path a JOIN docs_pages p ON p.id=a.parent_id AND p.document_id=s.document_id
    )
    SELECT 1 FROM path p LEFT JOIN docs_rows r ON r.document_id=s.document_id AND r.page_id=p.id
        LEFT JOIN docs_row_limits l ON l.document_id=s.document_id AND l.row_id=r.id AND l.member_id=s.member_id
    WHERE p.state IN ('archived','trashed') OR l.mode='hidden'
));

CREATE VIEW docs_inbox AS
SELECT n.*,NULL::uuid AS comment_id,NULL::uuid AS property_id FROM docs_visible_notifications n
UNION ALL
SELECT n.id,s.document_id,s.member_id,c.created_at,n.read_at,
    CASE WHEN c.id=t.id THEN 'comment' ELSE 'reply' END,s.page_id,c.id,t.property_id
FROM docs_active_subscriptions s
JOIN docs_comment_notifications n ON n.document_id=s.document_id AND n.subscription=s.version
JOIN docs_thread_comments c ON c.document_id=n.document_id AND c.id=n.comment_id
JOIN docs_threads t ON t.document_id=c.document_id AND t.id=c.thread_id
    AND t.page_id IS NOT DISTINCT FROM s.page_id AND NOT t.property_deleted;
